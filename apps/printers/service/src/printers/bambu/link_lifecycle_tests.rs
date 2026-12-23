use super::*;
use bytes::BytesMut;
use rumqttc::{ConnAck, Publish};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{advance, pause, timeout};

use crate::printers::bambu::{Live, REFRESH_REPORT};
use crate::printers::protocol::{DeveloperMode, Target};

const WAIT: Duration = Duration::from_secs(2);
const TOPIC: &str = "device/fixture/report";
type FixtureResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

async fn connected_link(record: Option<RecordBambuMode>) -> FixtureResult<(Link, TcpStream)> {
    // Exercise the report reader through MQTT on loopback; this fixture needs no printer or TLS.
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let options = MqttOptions::new("fixture-reader", address.ip().to_string(), address.port());
    let (client, events) = AsyncClient::new(options, 2);
    let link = Link::reading(client, "fixture", events, record, false);
    let (mut peer, _) = timeout(WAIT, listener.accept()).await??;
    let mut connect = [0; 128];
    assert_ne!(timeout(WAIT, peer.read(&mut connect)).await??, 0);
    let mut ack = BytesMut::new();
    ConnAck::new(ConnectReturnCode::Success, false).write(&mut ack)?;
    peer.write_all(&ack).await?;
    Ok((link, peer))
}

async fn send_report(
    peer: &mut TcpStream,
    topic: &str,
    retained: bool,
    data: Value,
) -> FixtureResult {
    send_publish(peer, topic, retained, data.to_string()).await
}

async fn send_publish(
    peer: &mut TcpStream,
    topic: &str,
    retained: bool,
    payload: String,
) -> FixtureResult {
    let mut packet = Publish::new(topic, QoS::AtMostOnce, payload);
    packet.retain = retained;
    let mut wire = BytesMut::new();
    packet.write(&mut wire)?;
    peer.write_all(&wire).await?;
    Ok(())
}

async fn verified_link() -> FixtureResult<(Link, TcpStream)> {
    let (link, mut peer) = connected_link(None).await?;
    send_report(
        &mut peer,
        TOPIC,
        false,
        json!({"print": {"gcode_state": "RUNNING", "fun": "41C18FFF"}}),
    )
    .await?;
    assert!(link.report(WAIT).await.is_some());
    assert_eq!(link.observation().mode, DeveloperMode::On);
    Ok((link, peer))
}

async fn wait_for_pause(link: &Link) {
    loop {
        let changed = link.heard.notified();
        if link.reports().data["print"]["gcode_state"] == "PAUSE" {
            return;
        }
        changed.await;
    }
}

#[tokio::test]
async fn invalid_retained_or_unrelated_reports_cannot_change_the_live_mode() -> FixtureResult {
    let (link, mut peer) = verified_link().await?;
    let off = json!({"print": {"fun": "61C18FFF"}});
    send_report(&mut peer, TOPIC, true, off.clone()).await?;
    send_report(&mut peer, "device/other/report", false, off).await?;
    send_publish(&mut peer, TOPIC, false, "not a status object".into()).await?;
    send_report(
        &mut peer,
        TOPIC,
        false,
        json!({"print": {"gcode_state": "PAUSE"}}),
    )
    .await?;
    timeout(WAIT, wait_for_pause(&link)).await?;
    assert_eq!(link.observation().mode, DeveloperMode::On);
    Ok(())
}

#[tokio::test]
async fn a_refused_observation_ends_the_link_without_exposing_the_report() -> FixtureResult {
    let reject: RecordBambuMode = Arc::new(|_| Box::pin(async { false }));
    let (link, mut peer) = connected_link(Some(reject)).await?;
    send_report(
        &mut peer,
        TOPIC,
        false,
        json!({"print": {"gcode_state": "RUNNING", "fun": "61C18FFF"}}),
    )
    .await?;
    assert!(!timeout(WAIT, link.next_full(0)).await?);
    assert!(!link.is_alive());
    assert!(link.reports().data.is_null());
    assert_eq!(
        link.publish_control(WAIT, |_, _| panic!("cannot publish after a refused report")),
        Err(ControlError::Unreachable)
    );
    Ok(())
}

fn poison_report_lock(link: &Link) {
    let reports = Arc::clone(&link.report);
    let task = std::thread::spawn(move || {
        let _held = reports.lock().expect("fixture lock starts healthy");
        panic!("fixture writer stopped while holding the report");
    });
    assert!(task.join().is_err());
}

async fn send_idle(peer: &mut TcpStream) -> FixtureResult {
    send_report(
        peer,
        TOPIC,
        false,
        json!({"print": {"gcode_state": "IDLE", "fun": 0}}),
    )
    .await
}

#[tokio::test]
async fn the_reader_ends_if_the_report_lock_failed_before_receiving_a_packet() -> FixtureResult {
    let (mut link, mut peer) = connected_link(None).await?;
    poison_report_lock(&link);
    send_idle(&mut peer).await?;
    timeout(WAIT, &mut link.reader).await??;
    assert!(!link.is_alive());
    Ok(())
}

#[tokio::test]
async fn the_reader_ends_if_the_report_lock_fails_during_storage() -> FixtureResult {
    let writing = Arc::new(Notify::new());
    let committed = Arc::new(Notify::new());
    let state = (Arc::clone(&writing), Arc::clone(&committed));
    let record: RecordBambuMode = Arc::new(move |_| {
        let (writing, committed) = state.clone();
        Box::pin(async move {
            writing.notify_one();
            committed.notified().await;
            true
        })
    });
    let (mut link, mut peer) = connected_link(Some(record)).await?;
    send_idle(&mut peer).await?;
    timeout(WAIT, writing.notified()).await?;
    poison_report_lock(&link);
    committed.notify_one();
    timeout(WAIT, &mut link.reader).await??;
    assert!(!link.is_alive());
    Ok(())
}

#[tokio::test]
async fn losing_the_reader_wakes_a_wait_for_a_new_full_report() -> FixtureResult {
    let (link, peer) = verified_link().await?;
    // Wait for a report newer than the one we have. A closed socket must not leave this waiting
    // until the report timeout, and the old report must not count as a new one.
    let (received, ()) = tokio::join!(timeout(WAIT, link.next_full(1)), async { drop(peer) });
    assert!(!received?);
    assert!(!link.is_alive());
    Ok(())
}

#[tokio::test]
async fn an_unanswered_refresh_discards_old_status_but_not_conclusive_history() -> FixtureResult {
    let (link, _peer) = verified_link().await?;
    let mut live = Live {
        link: Some(link),
        ..Live::new(crate::BambuTrust::default())
    };

    pause();
    advance(REFRESH_REPORT).await;
    let target = Target {
        address: "127.0.0.1",
        username: None,
        secret: None,
        serial: None,
    };
    assert_eq!(
        live.ensure_status(target).await,
        Err(crate::printers::protocol::StatusError::Unreachable)
    );
    assert!(live.link.is_none());
    assert!(live.conclusive_on_previous_link);
    Ok(())
}
