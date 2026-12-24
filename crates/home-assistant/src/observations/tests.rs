pub(crate) mod postgres;
mod projection;

use std::collections::HashSet;
use std::time::Duration;

use futures::{FutureExt, SinkExt, StreamExt};
use prism3d_host_db::{Pool, query_pool};
use sea_query::{Expr, Query};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, watch};
use tokio::time::{Instant, advance, pause, resume, timeout};
use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};
use uuid::Uuid;

use super::{Connection, Subscription, client::Error, listen, next_refresh};

pub(crate) const SOURCE: Uuid = Uuid::from_u128(1);
pub(crate) const REVISION: Uuid = Uuid::from_u128(2);
pub(crate) const PLACE: Uuid = Uuid::from_u128(3);
pub(crate) const BINDING: Uuid = Uuid::from_u128(4);
pub(crate) const ADDRESS: &str = "http://fixture.invalid";

pub(crate) async fn configure(pool: &Pool, address: &str) {
    let query = Query::insert()
        .into_table("home_assistant_connection")
        .columns(["source_id", "revision", "url", "access_token"])
        .values_panic([
            Expr::val(SOURCE),
            Expr::val(REVISION),
            Expr::val(address),
            Expr::val("fixture"),
        ])
        .take();
    query_pool!(pool, query, query_with, execute).unwrap();
}

type Peer = WebSocketStream<TcpStream>;
const LIMIT: Duration = Duration::from_secs(2);

async fn send(peer: &mut Peer, value: Value) {
    peer.send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

async fn receive(peer: &mut Peer) -> Value {
    let frame = timeout(LIMIT, peer.next()).await.unwrap().unwrap().unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

async fn authenticate(listener: &TcpListener) -> Peer {
    let mut peer = accept_async(listener.accept().await.unwrap().0)
        .await
        .unwrap();
    send(&mut peer, json!({"type":"auth_required"})).await;
    assert_eq!(receive(&mut peer).await["type"], "auth");
    send(&mut peer, json!({"type":"auth_ok"})).await;
    peer
}

async fn snapshot(listener: &TcpListener, registry: Value, states: Value) {
    let mut peer = authenticate(listener).await;
    for (kind, result) in [
        ("config/entity_registry/list_for_display", registry),
        ("get_states", states),
    ] {
        let request = receive(&mut peer).await;
        assert_eq!(request["type"], kind);
        send(
            &mut peer,
            json!({"id":request["id"],"type":"result","success":true,"result":result}),
        )
        .await;
    }
}

pub(crate) async fn sample(registry: Value, states: Value) -> crate::devices::DeviceReadings {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let connection = manual(&listener);
    let (readings, ()) = tokio::join!(
        crate::client::device_readings(&connection),
        snapshot(&listener, registry, states)
    );
    readings.unwrap()
}

fn manual(listener: &TcpListener) -> Connection {
    Connection::manual(
        format!("http://{}", listener.local_addr().unwrap()),
        "fixture".to_owned(),
    )
}

async fn accept_subscription(listener: &TcpListener, success: bool) -> Peer {
    let mut peer = authenticate(listener).await;
    assert_eq!(
        receive(&mut peer).await,
        json!({"id":1,"type":"subscribe_events","event_type":"state_changed"})
    );
    send(&mut peer, json!({"id":1,"type":"result","success":success})).await;
    peer
}

async fn subscribe(listener: &TcpListener, success: bool) -> (Result<Subscription, Error>, Peer) {
    let connection = manual(listener);
    tokio::join!(
        Subscription::connect(&connection),
        accept_subscription(listener, success)
    )
}

#[tokio::test]
async fn a_message_that_is_not_json_is_an_unexpected_reply() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let connection = Connection::manual(url, "fixture".to_owned());
    let serve = async {
        let mut peer = accept_async(listener.accept().await.unwrap().0)
            .await
            .unwrap();
        peer.send(Message::Text("not json".into())).await.unwrap();
        peer
    };
    let (refused, _peer) = tokio::join!(Subscription::connect(&connection), serve);
    assert!(matches!(refused, Err(Error::UnexpectedReply)));
}

#[tokio::test]
async fn a_saved_address_that_does_not_read_as_one_is_unreachable() {
    let connection = Connection::manual("not an address".to_owned(), "fixture".to_owned());
    let refused = Subscription::connect(&connection).await;
    assert!(matches!(refused, Err(Error::Unreachable)));
}

fn event(id: u64, entity: &str) -> Value {
    json!({"id":id,"type":"event","event":{
        "event_type":"state_changed","data":{"entity_id":entity,"new_state":null}
    }})
}

async fn burst(mut peer: Peer, count: usize) {
    send(&mut peer, event(2, "sensor.watts")).await;
    send(&mut peer, event(1, "sensor.unbound")).await;
    let mut other = event(1, "sensor.watts");
    other["event"]["event_type"] = json!("other");
    send(&mut peer, other).await;
    for _ in 0..count {
        send(&mut peer, event(1, "sensor.watts")).await;
    }
    peer.close(None).await.unwrap();
}

#[tokio::test]
async fn only_bound_changes_on_our_subscription_wake_a_refresh_and_bursts_coalesce() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    for count in [0, 32] {
        let (subscription, peer) = subscribe(&listener, true).await;
        let (_, bound) = watch::channel(HashSet::from(["sensor.watts".to_owned()]));
        let changed = Notify::new();
        let (result, ()) = tokio::join!(
            listen(subscription.unwrap(), bound, &changed),
            burst(peer, count),
        );
        assert!(matches!(result, Err(Error::Unreachable)));
        assert_eq!(changed.notified().now_or_never().is_some(), count > 0);
        assert!(changed.notified().now_or_never().is_none());
    }
}

async fn advance_clock(seconds: u64) {
    pause();
    advance(Duration::from_secs(seconds)).await;
    resume();
}

#[tokio::test(start_paused = true)]
async fn queued_changes_wait_one_second_then_a_quiet_socket_refreshes_after_thirty() {
    let changed = Notify::new();
    changed.notify_one();
    changed.notify_one();
    let start = Instant::now();
    next_refresh(&changed).await;
    assert_eq!(start.elapsed(), Duration::from_secs(1));
    next_refresh(&changed).await;
    assert_eq!(start.elapsed(), Duration::from_secs(31));
}

#[tokio::test]
async fn reconnects_after_refusal_and_processes_events_while_checking_the_heartbeat() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (refused, _) = subscribe(&listener, false).await;
    assert!(matches!(refused, Err(Error::UnexpectedReply)));

    let (subscription, mut peer) = subscribe(&listener, true).await;
    let (tx, mut rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        subscription
            .unwrap()
            .listen(|id| tx.send(id.to_owned()).unwrap())
            .await
    });
    send(&mut peer, event(1, "sensor.initial")).await;
    let initial = timeout(LIMIT, rx.recv()).await.unwrap().unwrap();
    assert_eq!(initial, "sensor.initial");
    advance_clock(15).await;
    assert_eq!(receive(&mut peer).await, json!({"id":2,"type":"ping"}));
    send(&mut peer, event(1, "sensor.during_ping")).await;
    send(&mut peer, json!({"id":2,"type":"pong"})).await;
    send(&mut peer, event(1, "sensor.after_pong")).await;
    for id in ["sensor.during_ping", "sensor.after_pong"] {
        assert_eq!(timeout(LIMIT, rx.recv()).await.unwrap().unwrap(), id);
    }

    advance_clock(15).await;
    assert_eq!(receive(&mut peer).await, json!({"id":3,"type":"ping"}));
    send(&mut peer, json!({"id":2,"type":"pong"})).await;
    send(&mut peer, event(1, "sensor.still_busy")).await;
    assert_eq!(
        timeout(LIMIT, rx.recv()).await.unwrap().unwrap(),
        "sensor.still_busy"
    );
    advance_clock(5).await;
    let result = timeout(LIMIT, task).await.unwrap().unwrap();
    assert!(matches!(result, Err(Error::HeartbeatTimedOut)));
}
