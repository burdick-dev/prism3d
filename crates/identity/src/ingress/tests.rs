use std::sync::{Arc, RwLock};

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{State, WebSocketUpgrade};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use http::HeaderValue;
use serde_json::{Value, json};

use super::*;

const ADA: &str = "33333333333343338333333333333333";
const GRACE: &str = "44444444444444448444444444444444";
const PATH: &str = "/api/hassio_ingress/fixture_12-3";

fn headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("x-ingress-path", HeaderValue::from_static(PATH));
    headers.insert(ID, HeaderValue::from_static(ADA));
    headers.insert(GROUPS, HeaderValue::from_static(MEMBER));
    headers
}

#[test]
fn only_stable_supported_supervisor_releases() {
    for v in ["2026.10.4", "2026.11.0", "2026.12.4", "2027.01.0"] {
        assert!(core::supported(v), "{v}");
    }
    for v in [
        "2026.10.3",
        "2026.10.4b1",
        "2026.12",
        "2027.13.0",
        "2027.1.1.1",
    ] {
        assert!(!core::supported(v), "{v}");
    }
    assert!(Ingress::new(String::new()).is_err());
    assert!(Ingress::new("bad\nvalue".into()).is_err());
}

#[test]
fn only_the_supervisor_socket_and_one_safe_ingress_prefix() {
    let mut request = headers();
    request.insert("x-forwarded-for", HeaderValue::from_static("172.30.32.2"));
    assert_eq!(prefix(Ipv4Addr::LOCALHOST.into(), &request), Err(DENIED));
    assert_eq!(prefix(SUPERVISOR.into(), &request), Ok(PATH));
    request.append("x-ingress-path", HeaderValue::from_static(PATH));
    assert_eq!(prefix(SUPERVISOR.into(), &request), Err(DENIED));
    for path in [
        "//other",
        "/api/hassio_ingress/",
        "/api/hassio_ingress/../a",
        "/api/hassio_ingress/a\"",
    ] {
        request.insert("x-ingress-path", HeaderValue::from_static(path));
        assert_eq!(prefix(SUPERVISOR.into(), &request), Err(DENIED));
    }
}

#[derive(Clone)]
struct Directory {
    info: Value,
    reply: Value,
}

type Shared = Arc<RwLock<Directory>>;

fn user(id: &str, group: &str) -> Value {
    json!({"id":id, "name":"Same name", "is_active":true, "system_generated":false,
           "is_owner":false, "group_ids":[group]})
}

async fn upgrade(ws: WebSocketUpgrade, State(state): State<Shared>) -> Response {
    ws.on_upgrade(move |socket| serve(socket, state))
}

async fn serve(mut socket: WebSocket, state: Shared) {
    let send = |data: Value| Message::Text(data.to_string().into());
    socket
        .send(send(json!({"type":"auth_required"})))
        .await
        .unwrap();
    let auth = socket.recv().await.unwrap().unwrap();
    let auth: Value = serde_json::from_slice(&auth.into_data()).unwrap();
    let greeting = if auth["access_token"] == "fixture" {
        "auth_ok"
    } else {
        "auth_invalid"
    };
    socket.send(send(json!({"type":greeting}))).await.unwrap();
    if greeting == "auth_invalid" {
        return;
    }
    let command = socket.recv().await.unwrap().unwrap();
    let command: Value = serde_json::from_slice(&command.into_data()).unwrap();
    assert_eq!(command, json!({"id":1,"type":"config/auth/list"}));
    let reply = state.read().unwrap().reply.clone();
    socket.send(send(reply)).await.unwrap();
}

async fn fixture() -> (Ingress, Shared) {
    let state = Arc::new(RwLock::new(Directory {
        info: json!({"result":"ok","data":{"supervisor":"2026.10.4"}}),
        reply: json!({"id":1,"type":"result","success":true,
            "result":[user(ADA, MEMBER),user(GRACE, ADMIN)]}),
    }));
    let app = Router::new()
        .route(
            "/info",
            get(
                |State(state): State<Shared>, headers: HeaderMap| async move {
                    assert_eq!(headers["authorization"], "Bearer fixture");
                    Json(state.read().unwrap().info.clone()).into_response()
                },
            ),
        )
        .route("/core/websocket", get(upgrade))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut ingress = Ingress::new("fixture".into()).unwrap();
    ingress.0.fixture(listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (ingress, state)
}

#[tokio::test]
async fn no_forged_identity_or_unsupported_group_can_substitute_for_the_claims() {
    let (ingress, _) = fixture().await;
    let mut request = headers();
    request.insert("x-prism3d-role", HeaderValue::from_static("admin"));
    request.insert("x-remote-user-name", HeaderValue::from_static("admin"));
    let peer = SUPERVISOR.into();
    let ada = ingress.verify(peer, &request).await.unwrap();
    assert_eq!(ada.identity(), ForwardedIdentity::Member(ada.profile()));
    assert_eq!(ada.authorize(Action::Administer).await, Err(DENIED));
    for name in [ID, GROUPS] {
        let mut bad = request.clone();
        bad.append(name, request[name].clone());
        assert!(ingress.verify(peer, &bad).await.is_err());
        bad.remove(name);
        assert!(ingress.verify(peer, &bad).await.is_err());
    }
    for (name, value) in [
        (ID, "not-an-id"),
        (ID, "00000000000000000000000000000000"),
        (ID, "33333333-3333-4333-8333-333333333333"),
        (GROUPS, "system-users,system-admin"),
        (GROUPS, "system-read-only"),
        (GROUPS, "system-admin"),
    ] {
        let mut bad = request.clone();
        bad.insert(name, HeaderValue::from_static(value));
        assert_eq!(ingress.verify(peer, &bad).await.err(), Some(DENIED));
    }
}

#[tokio::test]
async fn cached_admin_headers_do_not_outlive_membership_or_activation() {
    let (ingress, state) = fixture().await;
    let mut request = headers();
    let peer = SUPERVISOR.into();
    let ada = ingress.verify(peer, &request).await.unwrap();
    request.insert(ID, HeaderValue::from_static(GRACE));
    request.insert(GROUPS, HeaderValue::from_static(ADMIN));
    let grace = ingress.verify(peer, &request).await.unwrap();
    assert_ne!(ada.profile(), grace.profile());
    assert_eq!(grace.identity(), ForwardedIdentity::Admin(grace.profile()));
    assert!(grace.authorize(Action::Administer).await.is_ok());
    assert_eq!(
        grace.authorize(Action::Personal(ada.profile())).await,
        Err(DENIED)
    );
    state.write().unwrap().reply["result"][1]["group_ids"] = json!([MEMBER]);
    assert_eq!(grace.authorize(Action::Administer).await, Err(DENIED));
    assert_eq!(ingress.verify(peer, &request).await.err(), Some(DENIED));
    request.insert(GROUPS, HeaderValue::from_static(MEMBER));
    let member = ingress.verify(peer, &request).await.unwrap();
    assert_eq!(member.profile(), grace.profile());
    for (field, value) in [("is_active", false), ("system_generated", true)] {
        let mut record = user(GRACE, MEMBER);
        record[field] = json!(value);
        state.write().unwrap().reply["result"] = json!([record]);
        assert_eq!(
            member.authorize(Action::MaintainInventory).await,
            Err(DENIED)
        );
    }
    for users in [json!([]), json!([user(GRACE, MEMBER), user(GRACE, MEMBER)])] {
        state.write().unwrap().reply["result"] = users;
        assert_eq!(ingress.verify(peer, &request).await.err(), Some(DENIED));
    }
}

#[tokio::test]
async fn owners_are_admins_but_unverifiable_authority_is_never_cached() {
    let (ingress, state) = fixture().await;
    let mut request = headers();
    request.insert(GROUPS, HeaderValue::from_static(ADMIN));
    state.write().unwrap().reply["result"][0]["is_owner"] = json!(true);
    state.write().unwrap().reply["result"][0]["group_ids"] = json!([]);
    let owner = ingress.verify(SUPERVISOR.into(), &request).await.unwrap();
    assert!(owner.access().allows(Action::Administer));
    for field in ["success", "id", "type"] {
        let original = state.read().unwrap().reply.clone();
        state.write().unwrap().reply[field] = Value::Null;
        assert_eq!(owner.authorize(Action::Administer).await, Err(UNAVAILABLE));
        state.write().unwrap().reply = original;
    }
    state.write().unwrap().reply["success"] = json!(false);
    assert_eq!(owner.authorize(Action::Administer).await, Err(UNAVAILABLE));
    state.write().unwrap().info["data"]["supervisor"] = json!("2026.10.3");
    assert_eq!(owner.authorize(Action::Administer).await, Err(UNAVAILABLE));
}

#[tokio::test]
async fn a_supervisor_that_does_not_answer_leaves_the_claims_unverified() {
    // A port nothing listens on: its listener is gone before the first request.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut ingress = Ingress::new("fixture".into()).unwrap();
    ingress.0.fixture(listener.local_addr().unwrap());
    drop(listener);
    let refused = ingress.verify(SUPERVISOR.into(), &headers()).await;
    assert_eq!(refused.err(), Some(UNAVAILABLE));
}

#[tokio::test]
async fn a_supervisor_answer_past_the_size_limit_leaves_the_claims_unverified() {
    let (ingress, state) = fixture().await;
    state.write().unwrap().info["padding"] = json!("x".repeat(1 << 20));
    let refused = ingress.verify(SUPERVISOR.into(), &headers()).await;
    assert_eq!(refused.err(), Some(UNAVAILABLE));
}

#[tokio::test]
async fn a_person_in_more_than_one_group_is_denied() {
    let (ingress, state) = fixture().await;
    state.write().unwrap().reply["result"][0]["group_ids"] = json!([MEMBER, ADMIN]);
    let refused = ingress.verify(SUPERVISOR.into(), &headers()).await;
    assert_eq!(refused.err(), Some(DENIED));
}
