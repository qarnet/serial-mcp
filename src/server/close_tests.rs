//! Close through the HTTP handler factory with just enough budget for the live rings.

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
use tokio::sync::oneshot;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(2);
const RING: usize = 4096;

struct Gate {
    started: Option<oneshot::Sender<()>>,
    finish: oneshot::Receiver<io::Result<()>>,
}

// Only the first port blocks in shutdown. Other ports and reopens close normally.
struct Ports(Mutex<Option<Gate>>);
struct Backend(Option<Gate>);

impl PortProvider for Ports {
    fn list_available(&self) -> crate::error::Result<Vec<PortInfo>> {
        Ok(Vec::new())
    }
}

#[async_trait::async_trait]
impl ConnectionOpener for Ports {
    async fn open(&self, config: ConnectionConfig) -> crate::error::Result<SerialConnection> {
        let gate = self.0.lock().unwrap().take();
        Ok(SerialConnection::from_io_with_config(
            config,
            Box::new(Backend(gate)),
        ))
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
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let Some(gate) = &mut self.0 else {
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
    let (start, started) = oneshot::channel();
    let (finish, release) = oneshot::channel();
    let ports = Arc::new(Ports(Mutex::new(Some(Gate {
        started: Some(start),
        finish: release,
    }))));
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
