//! Per-connection TX worker for serialized write and flush operations.
//!
//! One [`TxSession`] per open connection owns a background task that is the
//! sole caller of `SerialConnection::write()` and
//! `SerialConnection::flush_buffers(Output)`. MCP write and flush tools enqueue
//! requests through a bounded mpsc channel and await oneshot acknowledgments.
//! The TX worker does not contend with the active RX pump.

use std::collections::HashMap;
use std::sync::Mutex as StdMutex;
use std::sync::{Arc, Weak};

use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};

use crate::error::SerialError;
use crate::serial::{FlushTarget, SerialConnection};

const TX_CHANNEL_CAPACITY: usize = 64;

type Sessions = AsyncMutex<HashMap<String, Arc<TxSession>>>;

enum TxRequest {
    Write {
        data: Arc<[u8]>,
        ack: oneshot::Sender<Result<usize, SerialError>>,
    },
    Flush {
        ack: oneshot::Sender<Result<(), SerialError>>,
    },
}

pub struct TxSession {
    connection_id: String,
    tx: StdMutex<Option<mpsc::Sender<TxRequest>>>,
    worker_task: StdMutex<Option<JoinHandle<()>>>,
}

impl TxSession {
    pub fn new(connection: Arc<SerialConnection>) -> Self {
        Self::with_registry(connection, Weak::new())
    }

    fn with_registry(connection: Arc<SerialConnection>, sessions: Weak<Sessions>) -> Self {
        let connection_id = connection.id().to_string();
        let close_token = connection.cancel_token();
        let (tx, rx) = mpsc::channel(TX_CHANNEL_CAPACITY);
        let handle = tokio::spawn(tx_worker(connection, rx, close_token, sessions));
        Self {
            connection_id,
            tx: StdMutex::new(Some(tx)),
            worker_task: StdMutex::new(Some(handle)),
        }
    }

    pub fn connection_id(&self) -> &str {
        &self.connection_id
    }

    pub async fn write(&self, data: Arc<[u8]>) -> Result<usize, SerialError> {
        let (ack_tx, ack_rx) = oneshot::channel();
        let tx = self
            .tx
            .lock()
            .expect("tx mutex poisoned")
            .as_ref()
            .cloned()
            .ok_or_else(|| SerialError::ConnectionClosed(self.connection_id.clone()))?;
        tx.send(TxRequest::Write { data, ack: ack_tx })
            .await
            .map_err(|_| SerialError::ConnectionClosed(self.connection_id.clone()))?;
        ack_rx
            .await
            .map_err(|_| SerialError::ConnectionClosed(self.connection_id.clone()))?
    }

    pub async fn flush_output(&self) -> Result<(), SerialError> {
        let (ack_tx, ack_rx) = oneshot::channel();
        let tx = self
            .tx
            .lock()
            .expect("tx mutex poisoned")
            .as_ref()
            .cloned()
            .ok_or_else(|| SerialError::ConnectionClosed(self.connection_id.clone()))?;
        tx.send(TxRequest::Flush { ack: ack_tx })
            .await
            .map_err(|_| SerialError::ConnectionClosed(self.connection_id.clone()))?;
        ack_rx
            .await
            .map_err(|_| SerialError::ConnectionClosed(self.connection_id.clone()))?
    }

    pub async fn shutdown_and_join(&self) {
        let _ = self.tx.lock().expect("tx mutex poisoned").take();
        let handle = self
            .worker_task
            .lock()
            .expect("worker_task mutex poisoned")
            .take();
        if let Some(h) = handle {
            let _ = h.await;
        }
    }
}

async fn tx_worker(
    connection: Arc<SerialConnection>,
    mut rx: mpsc::Receiver<TxRequest>,
    close_token: CancellationToken,
    sessions: Weak<Sessions>,
) {
    let conn_id = connection.id().to_string();
    info!("tx_session: worker entered for {conn_id}");

    loop {
        let req = tokio::select! {
            _ = close_token.cancelled() => break,
            req = rx.recv() => match req {
                Some(r) => r,
                None => break,
            },
        };
        match req {
            TxRequest::Write { data, ack } => {
                let result = connection.write(&data).await;
                let _ = ack.send(result);
            }
            TxRequest::Flush { ack } => {
                let result = connection.flush_buffers(FlushTarget::Output).await;
                let _ = ack.send(result);
            }
        }
    }

    // Close may fail, lose its waiter or run on another handler. Retire this
    // handler's entry on terminal close without keeping its registry alive.
    if close_token.is_cancelled() {
        if let Some(sessions) = sessions.upgrade() {
            sessions.lock().await.remove(&conn_id);
        }
    }
    info!("tx_session: worker exiting for {conn_id}");
}

pub struct TxSessionManager {
    sessions: Arc<Sessions>,
}

impl Default for TxSessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TxSessionManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::default(),
        }
    }

    pub async fn get_or_create(&self, connection: Arc<SerialConnection>) -> Arc<TxSession> {
        let conn_id = connection.id().to_string();
        let mut sessions = self.sessions.lock().await;
        if let Some(existing) = sessions.get(&conn_id) {
            return Arc::clone(existing);
        }
        let session = Arc::new(TxSession::with_registry(
            connection,
            Arc::downgrade(&self.sessions),
        ));
        sessions.insert(conn_id, Arc::clone(&session));
        debug!(
            "tx_session: created new session for connection {}",
            session.connection_id()
        );
        session
    }

    pub async fn remove(&self, connection_id: &str) {
        let session = {
            let mut sessions = self.sessions.lock().await;
            sessions.remove(connection_id)
        };
        if let Some(session) = session {
            session.shutdown_and_join().await;
            info!("tx_session: removed session for connection {connection_id}");
        }
    }

    pub async fn count(&self) -> usize {
        self.sessions.lock().await.len()
    }

    pub async fn get(&self, connection_id: &str) -> Option<Arc<TxSession>> {
        self.sessions.lock().await.get(connection_id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial::test_support::loopback_connection;
    use std::time::Duration;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn tx_write_bytes_reach_peer() {
        let (conn, mut peer) = loopback_connection("test-write-peer");
        let conn = Arc::new(conn);
        let session = TxSession::new(Arc::clone(&conn));

        let data: Arc<[u8]> = Arc::from(b"hello".as_slice());
        let n = session.write(data).await.unwrap();
        assert_eq!(n, 5);

        let mut buf = [0u8; 5];
        tokio::time::timeout(Duration::from_millis(500), peer.read_exact(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buf, b"hello");
    }

    #[tokio::test]
    async fn tx_sequential_writes_preserve_order() {
        let (conn, mut peer) = loopback_connection("test-write-order");
        let conn = Arc::new(conn);
        let session = TxSession::new(Arc::clone(&conn));

        for ch in b"ABCDE" {
            let data: Arc<[u8]> = Arc::from(vec![*ch].as_slice());
            session.write(data).await.unwrap();
        }

        let mut buf = [0u8; 5];
        tokio::time::timeout(Duration::from_millis(500), peer.read_exact(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buf, b"ABCDE");
    }

    #[tokio::test]
    async fn tx_write_during_active_pump_returns_quickly() {
        use crate::buffer_budget::AtomicBudget;
        use crate::rx_session::RxSessionManager;

        let (conn, _peer) = loopback_connection("test-write-fast");
        let conn = Arc::new(conn);
        let budget: Arc<dyn crate::buffer_budget::BufferBudget> =
            Arc::new(AtomicBudget::new(1024 * 1024, 1024 * 1024));
        let rx_mgr = RxSessionManager::new(
            budget,
            std::sync::Arc::new(crate::resource_events::ResourceEventHub::new(64)),
        );
        let _rx_session = rx_mgr.get_or_create(Arc::clone(&conn), 1024).await.unwrap();

        let tx_session = TxSession::new(Arc::clone(&conn));

        let start = std::time::Instant::now();
        let data: Arc<[u8]> = Arc::from(b"x".as_slice());
        tx_session.write(data).await.unwrap();
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(200),
            "write via TxSession took {elapsed:?}, should be fast even with pump active"
        );

        rx_mgr.remove(conn.id()).await;
    }

    #[tokio::test]
    async fn tx_flush_output_sequenced_after_writes() {
        let (conn, mut peer) = loopback_connection("test-flush-order");
        let conn = Arc::new(conn);
        let session = TxSession::new(Arc::clone(&conn));

        for ch in b"abc" {
            let data: Arc<[u8]> = Arc::from(vec![*ch].as_slice());
            session.write(data).await.unwrap();
        }
        session.flush_output().await.unwrap();

        let mut buf = [0u8; 3];
        tokio::time::timeout(Duration::from_millis(500), peer.read_exact(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&buf, b"abc");
    }

    #[tokio::test]
    async fn tx_close_while_writes_queued_returns_connection_closed() {
        let (conn, _peer) = loopback_connection("test-close-queued");
        let conn = Arc::new(conn);
        let session = TxSession::new(Arc::clone(&conn));

        conn.close().await.unwrap();

        let data: Arc<[u8]> = Arc::from(b"fail".as_slice());
        let result = session.write(data).await;
        assert!(
            matches!(result, Err(SerialError::ConnectionClosed(_))),
            "expected ConnectionClosed after close, got {result:?}"
        );
    }

    #[tokio::test]
    async fn tx_get_or_create_is_idempotent() {
        let (conn, _peer) = loopback_connection("test-idempotent");
        let conn = Arc::new(conn);
        let mgr = TxSessionManager::new();
        let s1 = mgr.get_or_create(Arc::clone(&conn)).await;
        let s2 = mgr.get_or_create(Arc::clone(&conn)).await;
        assert!(Arc::ptr_eq(&s1, &s2));
        assert_eq!(mgr.count().await, 1);
    }

    #[tokio::test]
    async fn tx_no_session_for_read_only_connection() {
        let (conn, _peer) = loopback_connection("test-read-only");
        let conn = Arc::new(conn);
        let mgr = TxSessionManager::new();
        assert_eq!(mgr.count().await, 0);

        use crate::buffer_budget::AtomicBudget;
        use crate::rx_session::RxSessionManager;
        let budget: Arc<dyn crate::buffer_budget::BufferBudget> =
            Arc::new(AtomicBudget::new(1024 * 1024, 1024 * 1024));
        let rx_mgr = RxSessionManager::new(
            budget,
            std::sync::Arc::new(crate::resource_events::ResourceEventHub::new(64)),
        );
        let rx_session = rx_mgr.get_or_create(Arc::clone(&conn), 1024).await.unwrap();
        drop(rx_session); // pump is running, no need to hold a consumer

        assert_eq!(mgr.count().await, 0);

        rx_mgr.remove(conn.id()).await;
    }

    // TX flush-before-delivery semantics.
    //
    // These tests cover flush-before-delivery. `queued_tx_connection` supplies
    // the mock `SerialIo` backend that models an OS transmit queue: bytes
    // written via `TxSession::write` remain queued until the device drains them,
    // while output flush discards undrained bytes before delivery. A real PTY
    // cannot model this because writes reach its kernel buffer immediately.

    /// Bytes written via `TxSession::write` land in the OS TX queue. A
    /// subsequent `flush_output` discards them before device drain, so the
    /// device never sees them. Proves flush-before-delivery.
    #[tokio::test]
    async fn tx_flush_output_drops_undrained_queued_tx() {
        use crate::serial::test_support::queued_tx_connection;

        let (conn, handle) = queued_tx_connection("test-flush-before-delivery");
        let conn = Arc::new(conn);
        let session = TxSession::new(Arc::clone(&conn));

        // Write a command. Bytes enter the OS TX queue before device drain.
        let data: Arc<[u8]> = Arc::from(b"ping\r\n".as_slice());
        let n = session.write(data).await.unwrap();
        assert_eq!(n, 6, "write should report all bytes accepted");
        assert_eq!(
            handle.tx_queue_len(),
            6,
            "bytes should be queued, not yet delivered to device"
        );

        // Flush output before device drain; this must discard queued bytes.
        session.flush_output().await.unwrap();
        assert_eq!(
            handle.tx_queue_len(),
            0,
            "flush(output) must discard undrained TX queue"
        );

        // The device now drains its RX; there must be nothing to drain.
        let drained = handle.drain_tx(64);
        assert!(
            drained.is_empty(),
            "device must receive nothing after flush-before-delivery, got {drained:?}"
        );

        // A later write still queues and drains, proving flush leaves the TX
        // path usable.
        let data2: Arc<[u8]> = Arc::from(b"pong\r\n".as_slice());
        session.write(data2).await.unwrap();
        assert_eq!(handle.tx_queue_len(), 6, "second write should queue");
        let drained2 = handle.drain_tx(64);
        assert_eq!(drained2, b"pong\r\n", "device should drain second write");
    }

    /// Flushing an empty TX queue is a no-op and does not affect later writes.
    /// Guards against discarding bytes written after the flush.
    #[tokio::test]
    async fn tx_flush_output_on_empty_queue_does_not_drop_later_write() {
        use crate::serial::test_support::queued_tx_connection;

        let (conn, handle) = queued_tx_connection("test-flush-empty-queue");
        let conn = Arc::new(conn);
        let session = TxSession::new(Arc::clone(&conn));

        // Flush an empty queue; it must succeed and change nothing.
        session.flush_output().await.unwrap();
        assert_eq!(handle.tx_queue_len(), 0);

        // A write after the flush must still be drainable by the device.
        let data: Arc<[u8]> = Arc::from(b"after\r\n".as_slice());
        session.write(data).await.unwrap();
        assert_eq!(handle.tx_queue_len(), 7);
        let drained = handle.drain_tx(64);
        assert_eq!(
            drained, b"after\r\n",
            "write after empty flush must survive"
        );
    }

    /// Flushing output after the device drains the queue does not affect
    /// delivered bytes. Proves `flush(output)` is a no-op on delivered TX.
    #[tokio::test]
    async fn tx_flush_output_after_drain_does_not_recall_delivered() {
        use crate::serial::test_support::queued_tx_connection;

        let (conn, handle) = queued_tx_connection("test-flush-after-drain");
        let conn = Arc::new(conn);
        let session = TxSession::new(Arc::clone(&conn));

        // Write, then let the device drain the queue before flushing.
        let data: Arc<[u8]> = Arc::from(b"delivered\r\n".as_slice());
        session.write(data).await.unwrap();
        let drained = handle.drain_tx(64);
        assert_eq!(drained, b"delivered\r\n", "device drains first");
        assert_eq!(handle.tx_queue_len(), 0, "queue empty after drain");

        // Flush output after delivery; it must succeed without recalling bytes.
        session.flush_output().await.unwrap();
        assert_eq!(handle.tx_queue_len(), 0);

        // Device has already received the bytes; a second drain yields nothing.
        let redrained = handle.drain_tx(64);
        assert!(redrained.is_empty(), "no double-delivery after flush");
    }
}
