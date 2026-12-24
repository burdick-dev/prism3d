//! The public filament API's clients and their tokens (#123 step 6, ADR 0021): a signed-in person
//! registers a client with a name and scopes and is shown its secret once; the client trades its id
//! and secret for a short-lived token with the OAuth client-credentials grant; revoking the client
//! refuses it a token and ends the tokens it had.

use crate::support;

use chrono::{DateTime, Utc};
use reqwest::{Method, Response};
use serde_json::Value;
use serde_json::json;
use sha2::{Digest, Sha256};
use support::Service;
use support::{local, public, service};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

const PROFILE: &str = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const CLIENTS: &str = "/api/filament/clients";
const TOKEN: &str = "/api/filament/v1/token";

/// A token request's fields.
type Form<'a> = &'a [(&'a str, &'a str)];

async fn register(service: &Service, name: &str, scopes: &[&str]) -> (u16, Value) {
    service
        .post(CLIENTS, json!({ "name": name, "scopes": scopes }))
        .await
}

async fn ask(service: &Service, form: &[(&str, &str)]) -> Response {
    reqwest::Client::new()
        .post(service.url(TOKEN))
        .form(form)
        .send()
        .await
        .expect("token request")
}

/// Asks for a token with `client`'s id and secret, and `extra` fields.
async fn token_for(service: &Service, client: &Value, extra: &[(&str, &str)]) -> Response {
    let mut form = vec![
        ("grant_type", "client_credentials"),
        ("client_id", client["id"].as_str().expect("id")),
        ("client_secret", client["secret"].as_str().expect("secret")),
    ];
    form.extend_from_slice(extra);
    ask(service, &form).await
}

async fn refusal(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body: Value = response.json().await.expect("an OAuth error");
    assert!(body.get("error_description").is_some(), "{body}");
    (status, body["error"].as_str().expect("error").to_string())
}

#[tokio::test]
async fn only_a_signed_in_person_registers_lists_or_revokes_a_client() {
    let service = service().await;
    for (method, path) in [
        (Method::GET, CLIENTS.to_string()),
        (Method::POST, CLIENTS.to_string()),
        (
            Method::DELETE,
            format!("{CLIENTS}/{}", uuid::Uuid::new_v4()),
        ),
    ] {
        let body =
            (method == Method::POST).then(|| json!({ "name": "Scale", "scopes": ["spools:read"] }));
        let request = reqwest::Client::new()
            .request(method.clone(), service.url(&path))
            .header("x-prism3d-role", "admin");
        let response = if let Some(body) = body {
            request.json(&body)
        } else {
            request
        }
        .send()
        .await
        .unwrap();
        assert_eq!(response.status(), 403, "{method} {path} without a profile");
    }
    let (status, listed) = service.send(Method::GET, CLIENTS, None).await;
    assert_eq!(status, 200);
    assert_eq!(listed["clients"], json!([]));
    assert_eq!(listed["scopes"].as_array().expect("scopes").len(), 8);
}

#[tokio::test]
async fn a_client_is_shown_its_secret_once_and_kept_only_as_a_hash() {
    let service = service().await;
    let (status, client) = register(
        &service,
        "  Home Assistant ",
        &["condition:write", "spools:read"],
    )
    .await;
    assert_eq!(status, 201, "{client}");
    assert_eq!(client["name"], "Home Assistant");
    assert_eq!(client["scopes"], json!(["spools:read", "condition:write"]));
    assert!(client["last_token_at"].is_null());
    let secret = client["secret"].as_str().expect("secret");

    let listed = service.get(CLIENTS).await;
    let listed = &listed["clients"][0];
    assert_eq!(listed["id"], client["id"]);
    assert!(listed.get("secret").is_none(), "{listed}");
    let stored: Vec<u8> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select secret_hash from api_clients"),
        fetch_one
    )
    .expect("stored");
    assert!(
        stored.as_slice() == Sha256::digest(secret.as_bytes()).as_slice(),
        "only the secret's hash is stored"
    );
}

#[tokio::test]
async fn a_client_needs_a_free_name_and_at_least_one_known_scope() {
    let service = service().await;
    for (name, scopes) in [
        ("  ", vec!["spools:read"]),
        (&*"x".repeat(81), vec!["spools:read"]),
        ("Scale", vec![]),
        ("Scale", vec!["spools:admin"]),
    ] {
        let (status, body) = register(&service, name, &scopes).await;
        assert_eq!(status, 422, "{name:?} {scopes:?}: {body}");
    }
    let (_, first) = register(&service, "Scale", &["condition:write"]).await;
    let (status, _) = register(&service, "scale", &["condition:write"]).await;
    assert_eq!(status, 409, "a client in use has that name");

    let path = format!("{CLIENTS}/{}", first["id"].as_str().expect("id"));
    let (status, _) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 204);
    let (status, _) = register(&service, "Scale", &["condition:write"]).await;
    assert_eq!(status, 201, "a revoked client's name is free again");
}

#[tokio::test]
async fn a_client_gets_a_token_with_the_scopes_it_asks_for_or_all_it_has() {
    let service = service().await;
    let (_, client) = register(&service, "Scale", &["spools:read", "condition:write"]).await;

    let answer = token_for(&service, &client, &[]).await;
    assert_eq!(answer.status(), 200);
    assert_eq!(answer.headers()["cache-control"], "no-store");
    let token: Value = answer.json().await.expect("token");
    assert_eq!(token["token_type"], "Bearer");
    assert_eq!(token["expires_in"], 3600);
    assert_eq!(token["scope"], "spools:read condition:write");
    let access = token["access_token"].as_str().expect("access token");

    let narrowed: Value = token_for(&service, &client, &[("scope", "condition:write")])
        .await
        .json()
        .await
        .expect("token");
    assert_eq!(narrowed["scope"], "condition:write");
    assert_ne!(narrowed["access_token"], access, "each token is new");

    let kept: Vec<Vec<u8>> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select token_hash from api_tokens"),
        fetch_all
    )
    .expect("tokens");
    assert_eq!(kept.len(), 2);
    for token in [
        access,
        narrowed["access_token"].as_str().expect("narrowed token"),
    ] {
        let hash = Sha256::digest(token.as_bytes());
        assert!(
            kept.iter()
                .any(|stored| stored.as_slice() == hash.as_slice()),
            "only the token's hash is stored"
        );
    }
    let listed = service.get(CLIENTS).await;
    assert!(listed["clients"][0]["last_token_at"].is_string());

    let (status, error) =
        refusal(token_for(&service, &client, &[("scope", "places:write")]).await).await;
    assert_eq!((status, error.as_str()), (400, "invalid_scope"));
}

#[tokio::test]
async fn a_token_asking_for_no_scope_or_for_what_is_not_a_scope_is_refused_as_an_invalid_scope() {
    let service = service().await;
    let (_, client) = register(&service, "Scale", &["spools:read"]).await;
    for scope in ["spools:admin", " "] {
        let (status, error) =
            refusal(token_for(&service, &client, &[("scope", scope)]).await).await;
        assert_eq!((status, error.as_str()), (400, "invalid_scope"), "{scope}");
    }
}

#[tokio::test]
async fn a_token_request_that_is_not_a_good_grant_is_refused_the_oauth_way() {
    let service = service().await;
    let (_, client) = register(&service, "Scale", &["spools:read"]).await;
    let id = client["id"].as_str().expect("id");
    let cases: [(Form, u16, &str); 6] = [
        (
            &[("client_id", id), ("client_secret", "x")],
            400,
            "invalid_request",
        ),
        (
            &[
                ("grant_type", "password"),
                ("client_id", id),
                ("client_secret", "x"),
            ],
            400,
            "unsupported_grant_type",
        ),
        (
            &[("grant_type", "client_credentials"), ("client_id", id)],
            400,
            "invalid_request",
        ),
        (
            &[
                ("grant_type", "client_credentials"),
                ("client_id", id),
                ("client_secret", "wrong"),
            ],
            401,
            "invalid_client",
        ),
        (
            &[
                ("grant_type", "client_credentials"),
                ("client_id", "scale"),
                ("client_secret", "x"),
            ],
            401,
            "invalid_client",
        ),
        (
            &[
                ("grant_type", "client_credentials"),
                ("client_id", PROFILE),
                ("client_secret", "x"),
            ],
            401,
            "invalid_client",
        ),
    ];
    for (form, status, error) in cases {
        assert_eq!(
            refusal(ask(&service, form).await).await,
            (status, error.to_string()),
            "{form:?}"
        );
    }
    let json = reqwest::Client::new()
        .post(service.url(TOKEN))
        .json(&json!({ "grant_type": "client_credentials", "client_id": id, "client_secret": client["secret"] }))
        .send()
        .await
        .expect("json");
    assert_eq!(refusal(json).await, (400, "invalid_request".to_string()));
}

#[tokio::test]
async fn a_revoked_client_gets_no_token_and_its_tokens_end() {
    let service = service().await;
    let (_, client) = register(&service, "Scale", &["spools:read"]).await;
    assert_eq!(token_for(&service, &client, &[]).await.status(), 200);

    let path = format!("{CLIENTS}/{}", client["id"].as_str().expect("id"));
    let (status, _) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 204);
    let tokens: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from api_tokens"),
        fetch_one
    )
    .expect("tokens");
    assert_eq!(tokens, 0);
    let (status, error) = refusal(token_for(&service, &client, &[]).await).await;
    assert_eq!((status, error.as_str()), (401, "invalid_client"));

    let (status, _) = service.send(Method::DELETE, &path, None).await;
    assert_eq!(status, 404, "it is no longer in use");
    let listed = service.get(CLIENTS).await;
    assert_eq!(listed["clients"], json!([]));
}

#[tokio::test]
async fn standalone_client_management_requires_both_an_admin_and_required_sign_in() {
    let (service, person) = local::with_member().await;
    let scopes = ["spools:read"];
    assert_eq!(service.fetch(CLIENTS).await.status(), 403);
    assert_eq!(register(&service, "Scale", &scopes).await.0, 403);
    local::set_required(&service, true).await;
    let (status, registered) = register(&service, "Scale", &scopes).await;
    assert_eq!(status, 201);
    let path = format!("{CLIENTS}/{}", registered["id"].as_str().unwrap());
    let url = service.url(CLIENTS);
    for (client, expected) in [
        (support::workshop_client("admin"), 401),
        (person.client(0), 403),
    ] {
        for request in [
            client.get(&url),
            client
                .post(&url)
                .json(&json!({"name":"Other", "scopes":scopes})),
            client.delete(service.url(&path)),
        ] {
            assert_eq!(request.send().await.unwrap().status(), expected);
        }
    }
    let listed = service.get(CLIENTS).await;
    assert_eq!(listed["clients"].as_array().unwrap().len(), 1);
    assert_eq!(listed["clients"][0]["id"], registered["id"]);
    local::set_required(&service, false).await;
    assert_eq!(service.send(Method::DELETE, &path, None).await.0, 403);
    assert_eq!(token_for(&service, &registered, &[]).await.status(), 404);
    local::set_required(&service, true).await;
    assert_eq!(token_for(&service, &registered, &[]).await.status(), 200);
}

/// The status code of an HTTP/1.1 status line.
fn status_of(line: &str) -> u16 {
    let mut parts = line.split(' ');
    assert_eq!(parts.next(), Some("HTTP/1.1"), "{line}");
    parts
        .next()
        .and_then(|code| code.parse().ok())
        .expect("a status code")
}

/// Hyper sends 100 Continue when the handler starts reading JSON, after admission.
async fn delayed_registration(service: &Service, cookie: String, change: impl Future<Output = ()>) {
    let url = reqwest::Url::parse(&service.url(CLIENTS)).unwrap();
    let mut stream = BufReader::new(TcpStream::connect(url.authority()).await.unwrap());
    let body = r#"{"name":"Scale","scopes":["spools:read"]}"#;
    let headers = format!(
        "POST {CLIENTS} HTTP/1.1\r\nHost: {}\r\nCookie: {cookie}\r\n\
         Expect: 100-continue\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        url.authority(),
        body.len()
    );
    stream.write_all(headers.as_bytes()).await.unwrap();
    let mut line = String::new();
    stream.read_line(&mut line).await.unwrap();
    assert_eq!(status_of(&line), 100, "{line}");
    line.clear();
    stream.read_line(&mut line).await.unwrap();
    assert_eq!(line, "\r\n");

    tokio::time::timeout(std::time::Duration::from_secs(5), change)
        .await
        .expect("waiting for a request body must not block revocation");
    stream.write_all(body.as_bytes()).await.unwrap();
    line.clear();
    stream.read_line(&mut line).await.unwrap();
    assert_eq!(status_of(&line), 403, "{line}");
    let count: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from api_clients"),
        fetch_one
    )
    .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn standalone_registration_rechecks_policy_grant_and_exact_passkey_after_reading_the_body() {
    let (service, person) = local::with_member().await;
    local::set_required(&service, true).await;
    let path = format!("/api/people/{}/access", person.id);
    let promote = json!({"version":0,"role":"admin"});
    assert_eq!(service.send(Method::PUT, &path, Some(promote)).await.0, 204);
    delayed_registration(
        &service,
        person.cookie(1),
        local::set_required(&service, false),
    )
    .await;
    local::set_required(&service, true).await;

    let spare = person.another_device(&service.host_pool).await;
    delayed_registration(&service, person.cookie(1), async {
        let url = service.url(&format!("/api/people/passkeys/{}", person.passkey));
        assert_eq!(
            spare.client(1).delete(url).send().await.unwrap().status(),
            204
        );
    })
    .await;
    delayed_registration(&service, spare.cookie(1), async {
        let demote = json!({"version":1,"role":"member","printer_ids":null});
        assert_eq!(service.send(Method::PUT, &path, Some(demote)).await.0, 204);
    })
    .await;
}

async fn reader_token(service: &Service, registered: &Value) -> String {
    let response = token_for(service, registered, &[("scope", "spools:read")]).await;
    assert_eq!(response.status(), 200);
    let token: Value = response.json().await.unwrap();
    assert_eq!(token["scope"], "spools:read");
    token["access_token"].as_str().unwrap().to_string()
}

async fn read_spools(service: &Service, token: &str) -> u16 {
    public::get(service, Some(token), "/spools", "/spools")
        .await
        .0
}

/// Ages the existing tokens without waiting for the service's clock.
pub(super) async fn expire_tokens(service: &Service) {
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query("update api_tokens set expires_at = $1")
            .bind(time(DateTime::<Utc>::UNIX_EPOCH)),
        execute
    )
    .expect("expire tokens");
}

#[tokio::test]
async fn standalone_tokens_are_scoped_independent_of_sessions_and_revocable() {
    let service = local::required().await;
    let (status, registered) = register(&service, "Scale", &["spools:read", "places:read"]).await;
    assert_eq!(status, 201);
    let token = reader_token(&service, &registered).await;
    assert_eq!(read_spools(&service, &token).await, 200);
    assert_eq!(
        public::get(&service, Some(&token), "/places", "/places")
            .await
            .0,
        403
    );

    // Neither an Admin cookie nor an integration token works in the other API.
    let stock = service.url("/api/filament/v1/spools");
    assert_eq!(service.fetch("/api/filament/v1/spools").await.status(), 401);
    let client = reqwest::Client::new();
    let private = client
        .get(service.url("/api/filament/spools"))
        .bearer_auth(&token);
    assert_eq!(private.send().await.unwrap().status(), 401);
    local::set_required(&service, false).await;
    let hidden = client.get(&stock).bearer_auth(&token).send().await.unwrap();
    assert_eq!(hidden.status(), 404);
    local::set_required(&service, true).await;

    let fresh = reader_token(&service, &registered).await;
    assert_eq!(read_spools(&service, &fresh).await, 200);
    expire_tokens(&service).await;
    assert_eq!(read_spools(&service, &fresh).await, 401);
    let current = reader_token(&service, &registered).await;
    assert_eq!(read_spools(&service, &current).await, 200);
    let path = format!("{CLIENTS}/{}", registered["id"].as_str().unwrap());
    assert_eq!(service.send(Method::DELETE, &path, None).await.0, 204);
    assert_eq!(read_spools(&service, &current).await, 401);
    assert_eq!(token_for(&service, &registered, &[]).await.status(), 401);
}
