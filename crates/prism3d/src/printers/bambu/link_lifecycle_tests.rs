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

async fn connected_link() -> (Link, TcpStream) {
    // Exercise the report reader through MQTT on loopback; this fixture needs no printer or TLS.
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind broker");
    let address = listener.local_addr().expect("broker address");
    let options = MqttOptions::new("fixture-reader", address.ip().to_string(), address.port());
    let (client, events) = AsyncClient::new(options, 2);
    let link = Link::reading(client, "fixture", events);
    let (mut peer, _) = timeout(WAIT, listener.accept())
        .await
        .expect("reader connects")
        .expect("accept reader");
    let mut connect = [0; 128];
    assert_ne!(
        timeout(WAIT, peer.read(&mut connect))
            .await
            .expect("reader sends CONNECT")
            .expect("read CONNECT"),
        0
    );
    let mut ack = BytesMut::new();
    ConnAck::new(ConnectReturnCode::Success, false)
        .write(&mut ack)
        .expect("encode CONNACK");
    peer.write_all(&ack).await.expect("send CONNACK");
    (link, peer)
}

async fn send_report(peer: &mut TcpStream, topic: &str, retained: bool, data: Value) {
    let mut packet = Publish::new(topic, QoS::AtMostOnce, data.to_string());
    packet.retain = retained;
    let mut wire = BytesMut::new();
    packet.write(&mut wire).expect("encode report");
    peer.write_all(&wire).await.expect("send report");
}

async fn verified_link() -> (Link, TcpStream) {
    let (link, mut peer) = connected_link().await;
    send_report(
        &mut peer,
        TOPIC,
        false,
        json!({"print": {"gcode_state": "RUNNING", "fun": "41C18FFF"}}),
    )
    .await;
    assert!(link.report(WAIT).await.is_some());
    assert_eq!(link.observation().mode, DeveloperMode::On);
    (link, peer)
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
async fn retained_or_unrelated_reports_cannot_change_the_live_mode() {
    let (link, mut peer) = verified_link().await;
    let off = json!({"print": {"fun": "61C18FFF"}});
    send_report(&mut peer, TOPIC, true, off.clone()).await;
    send_report(&mut peer, "device/other/report", false, off).await;
    send_report(
        &mut peer,
        TOPIC,
        false,
        json!({"print": {"gcode_state": "PAUSE"}}),
    )
    .await;
    timeout(WAIT, wait_for_pause(&link))
        .await
        .expect("the later partial report was applied");
    assert_eq!(link.observation().mode, DeveloperMode::On);
}

#[tokio::test]
async fn losing_the_reader_wakes_a_wait_for_a_new_full_report() {
    let (link, peer) = verified_link().await;
    // Wait for a report newer than the one we have. A closed socket must not leave this waiting
    // until the report timeout, and the old report must not count as a new one.
    let (received, ()) = tokio::join!(timeout(WAIT, link.next_full(1)), async { drop(peer) });
    assert!(!received.expect("the reader woke its waiter"));
    assert!(!link.is_alive());
}

#[tokio::test]
async fn an_unanswered_refresh_discards_old_status_but_not_conclusive_history() {
    let (link, _peer) = verified_link().await;
    let mut live = Live {
        link: Some(link),
        ..Live::default()
    };
    assert_eq!(live.observation(false).mode, DeveloperMode::Unverified);

    pause();
    advance(REFRESH_REPORT).await;
    let target = Target {
        address: "127.0.0.1",
        username: None,
        secret: None,
        serial: None,
    };
    assert_eq!(live.ensure_status(target).await, Err(()));
    assert!(live.link.is_none());
    let observation = live.observation(true);
    assert_eq!(observation.mode, DeveloperMode::Unverified);
    assert!(observation.conclusive_seen);
}
