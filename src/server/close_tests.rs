//! Exercise port ownership, buffer limits and close through the HTTP handler factory.

use super::*;
use crate::buffer_budget::AtomicBudget;
use crate::serial::{
    ConnectionConfig, ConnectionOpener, FlowControl, FlushTarget, PortInfo, SerialConnection,
    SerialIo,
};
use std::io;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(2);
const RING: usize = 4096;

struct Gate {
    started: Option<oneshot::Sender<()>>,
    finish: oneshot::Receiver<io::Result<()>>,
}

type Writes = mpsc::UnboundedSender<(String, Vec<u8>)>;

#[derive(Default)]
struct Ports {
    next_close: Mutex<Option<Gate>>,
    writes: Option<Writes>,
}

impl Ports {
    fn gate_next_close(&self) -> (oneshot::Receiver<()>, oneshot::Sender<io::Result<()>>) {
        let (start, started) = oneshot::channel();
        let (finish, release) = oneshot::channel();
        *self.next_close.lock().unwrap() = Some(Gate {
            started: Some(start),
            finish: release,
        });
        (started, finish)
    }
}

struct Backend {
    gate: Option<Gate>,
    port: String,
    writes: Option<Writes>,
}

impl PortProvider for Ports {
    fn list_available(&self) -> crate::error::Result<Vec<PortInfo>> {
        Ok(vec![serde_json::from_value(serde_json::json!({
            "name": "B", "display_name": "B", "description": "test port", "transport": "unknown"
        }))
        .unwrap()])
    }
}

#[async_trait::async_trait]
impl ConnectionOpener for Ports {
    async fn open(&self, config: ConnectionConfig) -> crate::error::Result<SerialConnection> {
        let io = Backend {
            gate: self.next_close.lock().unwrap().take(),
            port: config.port.clone(),
            writes: self.writes.clone(),
        };
        Ok(SerialConnection::from_io_with_config(config, Box::new(io)))
    }
}

impl AsyncRead for Backend {
    fn poll_read(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        _: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Poll::Pending
    }
}

impl AsyncWrite for Backend {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        if let Some(writes) = &self.writes {
            writes.send((self.port.clone(), data.to_vec())).unwrap();
        }
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let Some(gate) = &mut self.gate else {
            return Poll::Ready(Ok(()));
        };
        if let Some(started) = gate.started.take() {
            started.send(()).unwrap();
        }
        std::future::Future::poll(Pin::new(&mut gate.finish), cx).map(Result::unwrap)
    }
}

impl SerialIo for Backend {
    fn clear_os_buffers(&self, _: FlushTarget) -> io::Result<()> {
        Ok(())
    }
    fn set_dtr_rts(&mut self, _: bool, _: bool) -> io::Result<()> {
        Ok(())
    }
    fn set_flow_control(&mut self, _: FlowControl) -> io::Result<()> {
        Ok(())
    }
    fn set_break_state(&self, _: bool) -> io::Result<()> {
        Ok(())
    }
}

async fn open(handler: SerialHandler, port: &str) -> Result<String, String> {
    let args = serde_json::from_value(serde_json::json!({
        "port": port, "rx_buffer_size": RING, "profile_mode": "none"
    }))
    .unwrap();
    handler
        .open(Parameters(args))
        .await
        .map(|r| r.0.connection_id)
}

async fn close(handler: SerialHandler, connection_id: String) -> Result<(), String> {
    handler
        .close(Parameters(CloseArgs { connection_id }))
        .await
        .map(|_| ())
}

enum Outcome {
    CancelCaller,
    FailShutdown,
}

async fn exercise_close(outcome: Outcome, with_other_port: bool) {
    let ports = Arc::new(Ports::default());
    let (started, finish) = ports.gate_next_close();
    let manager = Arc::new(ConnectionManager::with_opener(ports.clone()));
    let shutdown = CancellationToken::new();
    let capacity = if with_other_port { RING * 2 } else { RING };
    let budget = Arc::new(AtomicBudget::new(capacity, RING));
    let (factory, supervisor) = SerialHandler::builder()
        .connections(manager.clone())
        .port_provider(ports)
        .budget(budget.clone())
        .build_http_factory(shutdown.clone());

    let id = open(factory(), "target").await.unwrap();
    let other = if with_other_port {
        Some(open(factory(), "other").await.unwrap())
    } else {
        None
    };
    assert_eq!(budget.available(), 0);
    let caller = tokio::spawn(close(factory(), id.clone()));
    timeout(WAIT, started).await.unwrap().unwrap();
    assert!(manager.get(&id).await.is_err());
    let assert_reserved = async || {
        let error = timeout(WAIT, open(factory(), "target"))
            .await
            .unwrap()
            .unwrap_err();
        assert!(error.contains("Port already opening"), "{error}");
    };
    assert_reserved().await;
    match outcome {
        Outcome::CancelCaller => {
            caller.abort();
            assert!(caller.await.unwrap_err().is_cancelled());
            assert_reserved().await;
            finish.send(Ok(())).unwrap();
        }
        Outcome::FailShutdown => {
            finish
                .send(Err(io::Error::other("injected shutdown failure")))
                .unwrap();
            let err = timeout(WAIT, caller).await.unwrap().unwrap().unwrap_err();
            assert!(err.contains("injected shutdown failure"), "{err}");
        }
    }

    // The first admitted open must have enough budget. Only a still-closing
    // port is retryable here.
    let fresh = timeout(WAIT, async {
        loop {
            match open(factory(), "target").await {
                Err(e) if e.contains("Port already opening") => tokio::task::yield_now().await,
                result => break result.unwrap(),
            }
        }
    })
    .await
    .unwrap();
    assert_ne!(id, fresh);
    assert_eq!(budget.available(), 0);
    if let Some(connection_id) = other {
        let status = factory()
            .get_status(Parameters(GetStatusArgs {
                connection_id: connection_id.clone(),
            }))
            .await
            .unwrap();
        assert!(status.0.is_open);
        assert_eq!(status.0.rx_buffer_size, RING);
        close(factory(), connection_id).await.unwrap();
    }
    close(factory(), fresh).await.unwrap();
    assert_eq!(budget.available(), capacity);
    shutdown.cancel();
    timeout(WAIT, supervisor).await.unwrap().unwrap();
}

#[tokio::test]
async fn cancelled_close_returns_ring_to_same_server() {
    exercise_close(Outcome::CancelCaller, false).await;
}

#[tokio::test]
async fn failed_close_preserves_io_error_and_returns_ring() {
    exercise_close(Outcome::FailShutdown, false).await;
}

#[tokio::test]
async fn close_cleanup_preserves_other_live_ring() {
    exercise_close(Outcome::CancelCaller, true).await;
    exercise_close(Outcome::FailShutdown, true).await;
}

async fn write(handler: &SerialHandler, id: &str, data: &str) {
    let args = serde_json::from_value(serde_json::json!({
        "connection_id": id, "data": data
    }))
    .unwrap();
    let result = handler.write(Parameters(args)).await.unwrap();
    assert_eq!(result.0.bytes_written, data.len());
}

#[tokio::test]
async fn stale_transact_cannot_recreate_a_closed_ring() {
    use crate::limits::DEFAULT_RX_BUFFER_SIZE;
    let (writes, mut wire) = mpsc::unbounded_channel();
    let ports = Arc::new(Ports {
        writes: Some(writes),
        ..Default::default()
    });
    let shutdown = CancellationToken::new();
    // Let a stale request reserve both its temporary read buffer and a ring.
    let total = DEFAULT_RX_BUFFER_SIZE + RING;
    let budget = Arc::new(AtomicBudget::new(total, total));
    let (factory, supervisor) = SerialHandler::builder()
        .connections(Arc::new(ConnectionManager::with_opener(ports.clone())))
        .port_provider(ports)
        .budget(budget.clone())
        .build_http_factory(shutdown.clone());
    let full_open = async || {
        let args = serde_json::from_value(serde_json::json!({
            "port":"A", "rx_buffer_size": DEFAULT_RX_BUFFER_SIZE, "max_buffered_bytes": RING
        }))
        .unwrap();
        factory()
            .open(Parameters(args))
            .await
            .unwrap()
            .0
            .connection_id
    };
    let id = full_open().await;
    let handler = factory();
    let (transport, _client) = tokio::io::duplex(8192);
    let server =
        rmcp::service::serve_directly::<RoleServer, _, _, _, _>(handler.clone(), transport, None);
    let args = serde_json::from_value(serde_json::json!({
        "connection_id":id, "data":"ping", "timeout_ms":100
    }))
    .unwrap();
    let mut request = std::pin::pin!(handler.transact(
        Default::default(),
        CancellationToken::new(),
        server.peer().clone(),
        Parameters(args)
    ));
    // Stop polling the caller once the TX worker delivers the bytes. Its
    // acknowledgement is queued, but the read half has not started yet.
    tokio::select! {
        biased;
        bytes = wire.recv() => assert_eq!(bytes.unwrap(), ("A".into(), b"ping".to_vec())),
        _ = &mut request => panic!("transact completed before the gate"),
        _ = tokio::time::sleep(WAIT) => panic!("no write"),
    }
    close(factory(), id.clone()).await.unwrap();
    let result = timeout(WAIT, request).await.unwrap();
    let fresh = timeout(WAIT, full_open()).await.unwrap();
    assert_ne!(id, fresh);
    assert!(matches!(result, Err(e) if e.contains("closed")));
    close(factory(), fresh).await.unwrap();
    assert_eq!(budget.available(), total);
    server.cancel().await.unwrap();
    shutdown.cancel();
    supervisor.await.unwrap();
}

async fn failed_open_rollback(profile: bool) {
    let ports = Arc::new(Ports::default());
    let shutdown = CancellationToken::new();
    let store = Arc::new(crate::profile_store::ProfileStore::ephemeral());
    store
        .upsert(
            serde_json::from_value(serde_json::json!({"name":"test"})).unwrap(),
            false,
        )
        .await
        .unwrap();
    let (factory, supervisor) = SerialHandler::builder()
        .connections(Arc::new(ConnectionManager::with_opener(ports.clone())))
        .port_provider(ports)
        .profile_store(store)
        .budget(Arc::new(AtomicBudget::new(RING, RING)))
        .build_http_factory(shutdown.clone());
    let a = open(factory(), "A").await.unwrap();
    let open_b = async || {
        if !profile {
            return open(factory(), "B").await;
        }
        let args = serde_json::from_value(serde_json::json!({
            "profile": "test", "rx_buffer_size": RING
        }))
        .unwrap();
        factory()
            .open_profile(Parameters(args))
            .await
            .map(|r| r.0.connection_id)
    };
    let error = open_b().await.unwrap_err();
    assert!(
        error.contains("insufficient program buffer budget"),
        "{error}"
    );
    let listed = factory().list_connections().await.unwrap().0.connections;
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].connection_id, a);
    write(&factory(), &a, "still live").await;
    close(factory(), a).await.unwrap();
    let b = timeout(WAIT, open_b()).await.unwrap().unwrap();
    close(factory(), b).await.unwrap();
    shutdown.cancel();
    supervisor.await.unwrap();
}

#[tokio::test]
async fn failed_open_releases_port() {
    failed_open_rollback(false).await;
}

#[tokio::test]
async fn failed_open_profile_releases_port() {
    failed_open_rollback(true).await;
}

async fn check_tx_cleanup(outcome: Outcome) {
    let (writes, mut wire) = mpsc::unbounded_channel();
    let ports = Arc::new(Ports {
        writes: Some(writes),
        ..Default::default()
    });
    let shutdown = CancellationToken::new();
    let (factory, supervisor) = SerialHandler::builder()
        .connections(Arc::new(ConnectionManager::with_opener(ports.clone())))
        .port_provider(ports.clone())
        .build_http_factory(shutdown.clone());
    let handler = factory();
    let tx = Arc::clone(&handler.tx_sessions);
    let other = open(handler.clone(), "other").await.unwrap();
    write(&handler, &other, "first").await;
    let baseline = tx.count().await;
    for data in ["one", "two", "three"] {
        let (started, finish) = ports.gate_next_close();
        let id = open(handler.clone(), "target").await.unwrap();
        write(&handler, &id, "target").await;
        let caller = tokio::spawn(close(handler.clone(), id.clone()));
        timeout(WAIT, started).await.unwrap().unwrap();
        match outcome {
            Outcome::CancelCaller => {
                caller.abort();
                assert!(caller.await.unwrap_err().is_cancelled());
                finish.send(Ok(())).unwrap();
            }
            Outcome::FailShutdown => {
                finish
                    .send(Err(io::Error::other("TX close failure")))
                    .unwrap();
                let error = caller.await.unwrap().unwrap_err();
                assert!(error.contains("TX close failure"));
            }
        }
        timeout(WAIT, async {
            while tx.count().await != baseline {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("retired TX session still registered");
        assert!(tx.get(&id).await.is_none());
        assert!(tx.get(&other).await.is_some());
        write(&handler, &other, data).await;
    }
    let mut received = Vec::new();
    while let Ok((port, bytes)) = wire.try_recv() {
        if port == "other" {
            received.extend(bytes);
        }
    }
    assert_eq!(received, b"firstonetwothree");
    close(handler, other).await.unwrap();
    assert_eq!(tx.count().await, 0);
    shutdown.cancel();
    supervisor.await.unwrap();
}

#[tokio::test]
async fn cancelled_close_releases_tx() {
    check_tx_cleanup(Outcome::CancelCaller).await;
}

#[tokio::test]
async fn failed_close_releases_tx() {
    check_tx_cleanup(Outcome::FailShutdown).await;
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn cancelled_queued_reconnect_allows_automatic_recovery() {
    let pty = nix::pty::openpty(None, None).unwrap();
    let path = nix::unistd::ttyname(&pty.slave).unwrap();
    let ports = Arc::new(Ports::default());
    let (started, release) = ports.gate_next_close();
    let manager = Arc::new(ConnectionManager::with_opener(ports.clone()));
    let shutdown = CancellationToken::new();
    let (factory, supervisor) = SerialHandler::builder()
        .connections(manager.clone())
        .port_provider(ports)
        .build_http_factory(shutdown.clone());
    let args = serde_json::from_value(serde_json::json!({
        "port": path, "reconnect_policy": {"enabled": true, "initial_delay_ms": 10}
    }))
    .unwrap();
    let id = factory()
        .open(Parameters(args))
        .await
        .unwrap()
        .0
        .connection_id;
    let conn = manager.get(&id).await.unwrap();
    let disconnect = tokio::spawn(async move {
        conn.mark_disconnected("lost endpoint".into()).await;
    });
    timeout(WAIT, started).await.unwrap().unwrap();
    // Poll the manual request until it queues behind backend shutdown, then
    // drop it without allowing the supervisor's next polling cycle to run.
    let handler = factory();
    tokio::select! {
        biased;
        _ = handler.reconnect(Parameters(ReconnectArgs { connection_id: id.clone() })) =>
            panic!("reconnect did not wait for backend shutdown"),
        _ = std::future::ready(()) => {}
    }
    release.send(Ok(())).unwrap();
    disconnect.await.unwrap();
    let conn = manager.get(&id).await.unwrap();
    timeout(WAIT, async {
        while conn.state() != crate::serial::ConnectionState::Open {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("automatic recovery stuck in {:?}", conn.state()));
    write(&handler, &id, "recovered").await;
    close(handler, id).await.unwrap();
    shutdown.cancel();
    supervisor.await.unwrap();
}
