//! Reconnect work belongs to the HTTP server, not to individual requests.

mod common;

use common::{connect_2026_07_28_client, TestServer};
use std::time::Duration;
use tokio::time::{sleep, timeout};

const WAIT: Duration = Duration::from_secs(3);

async fn exercise_client(server: &TestServer) -> anyhow::Result<()> {
    let (client, _) = connect_2026_07_28_client(server).await?;
    for _ in 0..16 {
        assert!(!client.peer().list_prompts(None).await?.prompts.is_empty());
    }
    client.cancel().await?;
    Ok(())
}

#[tokio::test]
async fn stateless_clients_leave_bounded_work_until_shutdown() -> anyhow::Result<()> {
    // This test owns its Tokio runtime. Allow HTTP connection tasks to drain
    // after cancellation, but no lasting growth over the idle server.
    let metrics = tokio::runtime::Handle::current().metrics();
    let before = metrics.num_alive_tasks();
    let server = TestServer::start().await;
    let idle = metrics.num_alive_tasks();
    let settle = async |limit| {
        let _ = timeout(WAIT, async {
            while metrics.num_alive_tasks() > limit {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        metrics.num_alive_tasks()
    };

    exercise_client(&server).await?;
    let sequential = settle(idle).await;
    tokio::try_join!(exercise_client(&server), exercise_client(&server))?;
    let concurrent = settle(idle).await;
    timeout(WAIT, server.shutdown_and_join()).await?;
    let stopped = settle(before).await;
    assert_eq!((sequential, concurrent, stopped), (idle, idle, before));

    // Cancellation without an orderly join must also release the poller.
    let server = TestServer::start().await;
    exercise_client(&server).await?;
    drop(server);
    assert_eq!(settle(before).await, before);
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn reconnects_between_clients_and_stops_retrying_on_shutdown() -> anyhow::Result<()> {
    use common::device_fixture::{DeviceFixture, DeviceFixtureConfig, PingPeer};
    use common::tool_request;
    use serde_json::json;
    use serial_mcp::serial::ConnectionState;

    let mut device =
        DeviceFixture::spawn(PingPeer::default(), DeviceFixtureConfig::default()).await?;
    let server = TestServer::start().await;
    let (client, _) = connect_2026_07_28_client(&server).await?;
    let opened = client
        .peer()
        .call_tool(tool_request(
            "open",
            json!({
                "port": device.port_path(),
                "reconnect_policy": {
                    "enabled": true, "max_attempts": 0,
                    "initial_delay_ms": 20, "max_delay_ms": 50
                }
            }),
        ))
        .await?;
    assert_ne!(opened.is_error, Some(true), "{opened:?}");
    let content = opened.structured_content.unwrap();
    let id = content["connection_id"].as_str().unwrap();
    let conn = server.manager.get(id).await?;
    client.cancel().await?;

    // Observe the public connection status without sending requests that
    // could accidentally restart supervision.
    let wait_for_retry = || async {
        while conn.status_snapshot().reconnect_attempts == 0 {
            sleep(Duration::from_millis(10)).await;
        }
    };
    device.disconnect_peer().await?;
    timeout(WAIT, wait_for_retry()).await?;
    device.replace_endpoint(PingPeer::default()).await?;
    timeout(WAIT, async {
        while conn.state() != ConnectionState::Open
            || conn.status_snapshot().reconnect_attempts != 0
        {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    let (client, _) = connect_2026_07_28_client(&server).await?;
    let written = client
        .peer()
        .call_tool(tool_request(
            "write",
            json!({"connection_id": id, "data": "ping\r\n"}),
        ))
        .await?;
    assert_ne!(written.is_error, Some(true), "{written:?}");
    device.wait_for(WAIT, |s| s.commands_accepted == 1).await?;
    client.cancel().await?;

    device.disconnect_peer().await?;
    timeout(WAIT, wait_for_retry()).await?;
    timeout(WAIT, server.shutdown_and_join()).await?;
    let attempts = conn.status_snapshot().reconnect_attempts;
    device.replace_endpoint(PingPeer::default()).await?;
    sleep(Duration::from_millis(500)).await;
    assert_eq!(conn.status_snapshot().reconnect_attempts, attempts);
    assert_eq!(conn.state(), ConnectionState::Disconnected);
    device.shutdown().await?;
    Ok(())
}
