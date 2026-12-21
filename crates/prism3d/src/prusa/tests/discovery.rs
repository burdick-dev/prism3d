use std::sync::{Arc, Mutex};

use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Json, Router};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Failure, Fields, finish, identity_server, issued, registration};

fn hello() -> Value {
    json!({"jsonrpc":"2.0", "id":1, "result":{
        "protocolVersion":"2025-11-25", "capabilities":{"tools":{}}
    }})
}

#[tokio::test]
async fn early_rejection_renews_only_on_the_next_explicit_check() {
    let token = |Form(fields): Form<Fields>| async move {
        if fields["grant_type"] == "refresh_token" {
            assert_eq!(fields["refresh_token"], "renew");
            return Json(issued("current"));
        }
        let mut initial = issued("rejected");
        initial["refresh_token"] = json!("renew");
        Json(initial)
    };
    let mcp = |headers: HeaderMap, body: Json<Value>| async move {
        if headers["authorization"] == "Bearer rejected" {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        identity_server(headers, body).await
    };
    let app = registration(
        Router::new()
            .route("/token", post(token))
            .route("/mcp", post(mcp)),
    )
    .await;
    let owner = Uuid::new_v4();
    let mut grant = finish(&app, owner).await.unwrap();
    assert_eq!(grant.verify_identity().await, Err(Failure::Rejected));
    assert_eq!(grant.tokens.access_token, "rejected");
    assert_eq!(grant.ensure_current().await, Ok(true));
    grant.verify_identity().await.unwrap();
    assert_eq!(grant.tokens.access_token, "current");
}

async fn check(responses: Vec<Response>) -> Result<[u8; 32], Failure> {
    check_as(Uuid::from_u128(1), responses).await
}

async fn check_as(owner: Uuid, responses: Vec<Response>) -> Result<[u8; 32], Failure> {
    let expected = responses.len();
    let script = Arc::new(Mutex::new((0, responses.into_iter())));
    let replies = script.clone();
    let handler = move || async move {
        let mut script = replies.lock().unwrap();
        script.0 += 1;
        script
            .1
            .next()
            .unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
    };
    let app = registration(
        Router::new()
            .route("/token", post(|| async { Json(issued("current")) }))
            .route("/mcp", post(handler)),
    )
    .await;
    let mut grant = finish(&app, owner).await.unwrap();
    let outcome = grant.verify_identity().await;
    // Also catch a forbidden tool call that would itself fail with Unavailable.
    assert_eq!(script.lock().unwrap().0, expected);
    outcome
}

#[tokio::test]
async fn authentication_outages_and_malformed_handshakes_stop_verification() {
    assert_eq!(
        check(vec![StatusCode::UNAUTHORIZED.into_response()]).await,
        Err(Failure::Reconnect)
    );
    assert_eq!(
        check(vec![StatusCode::TOO_MANY_REQUESTS.into_response()]).await,
        Err(Failure::Limited(0))
    );
    let mut wrong_version = hello();
    wrong_version["result"]["protocolVersion"] = json!("unsupported");
    let mut wrong_id = hello();
    wrong_id["id"] = json!(2);
    let mut missing_tools = hello();
    missing_tools["result"]["capabilities"] = json!({});
    for reply in [
        Redirect::temporary("/elsewhere").into_response(),
        Json(missing_tools).into_response(),
        Json(wrong_version).into_response(),
        Json(wrong_id).into_response(),
        ([("mcp-session-id", "not valid")], Json(hello())).into_response(),
        StatusCode::ACCEPTED.into_response(),
        "not json".into_response(),
        ([("content-type", "application/json")], "x".repeat(530_000)).into_response(),
        ([("content-type", "text/event-stream")], "x".repeat(530_000)).into_response(),
        ([("content-type", "text/event-stream")], "data: {}\n\n").into_response(),
    ] {
        assert_eq!(check(vec![reply]).await, Err(Failure::Unavailable));
    }
    assert_eq!(
        check(vec![
            Json(hello()).into_response(),
            StatusCode::OK.into_response()
        ])
        .await,
        Err(Failure::Unavailable)
    );
}

fn page(id: usize, name: &str, cursor: Option<&str>) -> Response {
    Json(json!({"jsonrpc":"2.0","id":id,"result":{
        "tools":[{"name":name}], "nextCursor":cursor
    }}))
    .into_response()
}

fn reply(result: Value) -> Value {
    json!({"jsonrpc":"2.0", "id":3, "result":result})
}

async fn verify(response: Response) -> Result<[u8; 32], Failure> {
    check(vec![
        Json(hello()).into_response(),
        StatusCode::ACCEPTED.into_response(),
        page(2, "auth_me", None),
        response,
    ])
    .await
}

#[tokio::test]
async fn empty_stream_primers_before_a_reply_are_not_json_rpc_messages() {
    let stream = |message: Value| {
        let body = format!("id: 1\r\ndata: \r\n\r\nid: 2\ndata:\n\ndata: {message}\n\n");
        ([("content-type", "text/event-stream")], body).into_response()
    };
    let tools = json!({"jsonrpc":"2.0", "id":2, "result":{"tools":[{"name":"auth_me"}]}});
    check(vec![
        stream(hello()),
        StatusCode::ACCEPTED.into_response(),
        stream(tools),
        stream(reply(json!({"structuredContent":{"id":"fixture"}}))),
    ])
    .await
    .unwrap();
    for body in ["data:\n\n", "data: invalid\n\n", "data: not-json\n\n"] {
        let bad = ([("content-type", "text/event-stream")], body).into_response();
        assert_eq!(check(vec![bad]).await, Err(Failure::Unavailable));
    }
}

#[tokio::test]
async fn discovery_uses_the_supported_version_returned_by_the_server() {
    let handler = |headers: HeaderMap, Json(body): Json<Value>| async move {
        let version = "2025-06-18";
        if body["method"] == "initialize" {
            let mut response = hello();
            response["result"]["protocolVersion"] = json!(version);
            return Json(response).into_response();
        }
        assert_eq!(headers["mcp-protocol-version"], version);
        match body["method"].as_str().unwrap() {
            "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
            "tools/list" => page(2, "auth_me", None),
            "tools/call" => {
                assert_eq!(body["params"], json!({"name":"auth_me","arguments":{}}));
                assert_eq!(body["id"], 3);
                Json(reply(json!({"structuredContent":{"id":42}}))).into_response()
            }
            _ => panic!("unexpected method"),
        }
    };
    let app = registration(
        Router::new()
            .route("/token", post(|| async { Json(issued("current")) }))
            .route("/mcp", post(handler)),
    )
    .await;
    let owner = Uuid::new_v4();
    let mut grant = finish(&app, owner).await.unwrap();
    grant.verify_identity().await.unwrap();
}

#[tokio::test]
async fn only_a_complete_catalogue_with_one_auth_me_permits_a_tool_call() {
    for pages in [
        vec![page(2, "", None)],
        vec![page(2, "auth_me_extra", None)],
        vec![page(2, "auth_me", Some("more")), page(3, "auth_me", None)],
        vec![page(2, "auth_me", Some(""))],
        vec![
            page(2, "auth_me", Some("stuck")),
            page(3, "second", Some("stuck")),
        ],
        (2..6)
            .map(|id| page(id, "tool", Some(&id.to_string())))
            .collect(),
        vec![Json(json!({"jsonrpc":"2.0","id":2,"error":{"code":-32601}})).into_response()],
        vec![Json(json!({"jsonrpc":"2.0","id":2,"result":{}})).into_response()],
    ] {
        let mut replies = vec![
            Json(hello()).into_response(),
            StatusCode::ACCEPTED.into_response(),
        ];
        replies.extend(pages);
        assert_eq!(check(replies).await, Err(Failure::Unavailable));
    }
}

fn text(account: Value) -> Value {
    json!({"type":"text","text":account.to_string()})
}

#[tokio::test]
async fn the_stable_id_is_matched_only_within_one_profile() {
    let account = json!({"id":"42","email":"first@example.invalid","full_name":"First"});
    let renamed = json!({"id":42,"email":"second@example.invalid","full_name":"Second"});
    let expected = verify(Json(reply(json!({"structuredContent":account}))).into_response())
        .await
        .unwrap();
    let other_profile = check_as(
        Uuid::from_u128(2),
        vec![
            Json(hello()).into_response(),
            StatusCode::ACCEPTED.into_response(),
            page(2, "auth_me", None),
            Json(reply(json!({"structuredContent":account}))).into_response(),
        ],
    )
    .await
    .unwrap();
    assert_ne!(other_profile, expected);
    for result in [
        json!({"structuredContent":account}),
        json!({"structuredContent":{"result":renamed},"content":[]}),
        json!({"content":[text(account.clone())]}),
        json!({"content":[text(json!({"result":renamed}))]}),
        json!({"structuredContent":account,"content":[text(renamed)],"isError":false}),
    ] {
        let digest = verify(Json(reply(result)).into_response()).await.unwrap();
        assert_eq!(digest, expected);
    }
    let other = json!({"structuredContent":{"id":"042","email":"first@example.invalid"}});
    let digest = verify(Json(reply(other)).into_response()).await.unwrap();
    assert_ne!(digest, expected);
}

#[tokio::test]
async fn invalid_ambiguous_or_disagreeing_identities_fail_closed() {
    let account = json!({"id":"first"});
    let other = json!({"id":"second"});
    for result in [
        json!({}),
        json!({"content":[]}),
        json!({"structuredContent":{"email":"only@example.invalid","full_name":"Only"}}),
        json!({"structuredContent":{"id":""}}),
        json!({"structuredContent":{"id":" \t"}}),
        json!({"structuredContent":{"id":true}}),
        json!({"structuredContent":{"id":42.5}}),
        json!({"structuredContent":{"id":null}}),
        json!({"structuredContent":{"id":["account"]}}),
        json!({"structuredContent":{"user":account}}),
        json!({"structuredContent":{"result":{"result":account}}}),
        json!({"structuredContent":{"id":"second","result":account}}),
        json!({"structuredContent":{"id":"first","error":"failure"}}),
        json!({"structuredContent":account,"isError":true}),
        json!({"structuredContent":account,"isError":"false"}),
        json!({"structuredContent":null,"content":[text(account.clone())]}),
        json!({"structuredContent":account,"content":[text(other.clone())]}),
        json!({"structuredContent":account,"content":{}}),
        json!({"structuredContent":account,"content":[{"type":"text","text":"not JSON"}]}),
        json!({"content":[text(account),text(other)]}),
        json!({"content":[{"type":"image","text":"{\"id\":42}"}]}),
        json!({"content":[{"type":"text","text":42}]}),
    ] {
        assert_eq!(
            verify(Json(reply(result)).into_response()).await,
            Err(Failure::Unavailable)
        );
    }
}

#[tokio::test]
async fn identity_replies_obey_the_same_transport_and_rpc_limits() {
    for (status, expected) in [
        (StatusCode::UNAUTHORIZED, Failure::Reconnect),
        (StatusCode::FORBIDDEN, Failure::Rejected),
        (StatusCode::TOO_MANY_REQUESTS, Failure::Limited(0)),
    ] {
        assert_eq!(verify(status.into_response()).await, Err(expected));
    }
    let mut wrong_id = reply(json!({"structuredContent":{"id":42}}));
    wrong_id["id"] = json!(2);
    let mut error = reply(json!({"structuredContent":{"id":42}}));
    error["error"] = json!({"code":-32601,"message":"provider error"});
    let large = reply(json!({"structuredContent":{"id":42,"padding":"x".repeat(530_000)}}));
    for response in [
        Json(wrong_id).into_response(),
        Json(error).into_response(),
        Json(large).into_response(),
        Json(json!({"jsonrpc":"2.0","id":3})).into_response(),
    ] {
        assert_eq!(verify(response).await, Err(Failure::Unavailable));
    }
}
