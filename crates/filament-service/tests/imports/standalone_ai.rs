//! The actual standalone host, local profile cookies and a loopback model.
//! Never contact a provider or use an installation's credentials.

use axum::{
    Json, Router,
    http::HeaderMap,
    routing::{get, post},
};
use prism3d_ai::{SettingsKey, key_check};
use reqwest::{Client, Method, RequestBuilder, StatusCode, header};
use serde_json::{Value, json};

use crate::support::{self, BASIC_RED, Service, local};

const PROVIDERS: &str = "/api/ai/providers";
const MODELS: &str = "/api/ai/models/invoice";
const PHOTO: &[u8] = b"\x89PNG\r\n\x1a\n fixture";

async fn provider() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = listener.local_addr().unwrap();
    let app = Router::new()
        .route(
            "/v1/models",
            get(|| async { Json(json!({"data": [{"id":"preferred"}, {"id":"backup"}]})) }),
        )
        .route("/v1/chat/completions", post(complete));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    host.to_string()
}

async fn complete(headers: HeaderMap, Json(body): Json<Value>) -> Result<Json<Value>, StatusCode> {
    if body["model"] == "preferred" {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    assert_eq!(body["model"], "backup");
    assert!(headers.contains_key(header::AUTHORIZATION));
    let found = json!({
        "purchase": true, "seller": "Fixture store", "order_number": "A-1",
        "order_date": null, "invoice_date": "2026-12-02", "currency": "USD",
        "lines": [{
            "name": "PLA Basic", "detail": "Red", "sku": null, "quantity": 1, "total": 19.99,
            "gift": false, "filament": {"brand": "Bambu Lab", "product": "PLA Basic",
                "color": "Red", "code": "10200", "bought_as": "spool", "net_grams": 1000,
                "pack": null, "bundle": false}
        }]
    });
    Ok(Json(
        json!({"choices":[{"message":{"content":found.to_string()}}]}),
    ))
}

fn connection(host: &str, key: Option<&str>) -> Value {
    json!({"kind":"openai_compatible", "address":format!("http://{host}/v1"),
           "confirmed_host":host, "key":key})
}

async fn answer(request: RequestBuilder, status: u16) -> Value {
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), status, "{}", response.url());
    let cache = response.headers()[header::CACHE_CONTROL].to_str().unwrap();
    let mut directives = cache.split(',').map(str::trim);
    assert!(
        directives.any(|directive| directive == "no-store"),
        "{cache}"
    );
    response.json().await.unwrap_or(Value::Null)
}

fn read(service: &Service, client: &Client, role: &str) -> RequestBuilder {
    client
        .post(service.url(&format!("/api/ai/invoices/read?model={role}")))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(PHOTO)
}

#[tokio::test]
async fn keyless_install_shares_only_admin_confirmed_services_and_not_model_choices() {
    let (service, person) = local::with_member().await;
    let member = person.client(0);
    let providers = service.url(PROVIDERS);
    let host = provider().await;
    let shared = connection(&host, None);
    let guest = Client::new();
    answer(
        guest
            .get(&providers)
            .header("x-prism3d-profile", person.id.to_string())
            .header("x-prism3d-role", "admin"),
        401,
    )
    .await;
    answer(read(&service, &guest, "preferred"), 401).await;
    assert_eq!(service.get(PROVIDERS).await["keeps_keys"], false);
    answer(
        member
            .post(&providers)
            .json(&connection(&host, Some("fixture"))),
        409,
    )
    .await;
    answer(member.post(&providers).json(&shared), 403).await;
    let (status, saved) = service.post(PROVIDERS, shared).await;
    assert_eq!(status, 201, "{saved}");
    assert_eq!(saved["shared"], true);
    let id = saved["id"].as_str().unwrap();
    let path = format!("{PROVIDERS}/{id}");
    let choices = json!({"preferred":{"provider":id,"model":"preferred"}});
    answer(member.put(service.url(MODELS)).json(&choices), 200).await;
    assert_eq!(service.get(MODELS).await["preferred"], Value::Null);
    answer(member.delete(service.url(&path)), 403).await;
    assert_eq!(service.send(Method::DELETE, &path, None).await.0, 204);
    assert_eq!(
        answer(read(&service, &member, "preferred"), 409).await["code"],
        "no_model"
    );
}

#[tokio::test]
async fn personal_invoice_backup_never_returns_its_key_and_is_reviewed_and_committed_but_not_used_by_an_admin()
 {
    let key = SettingsKey::from_hex(&"ab".repeat(32)).unwrap();
    let (service, person) =
        local::with_settings(filament_service::DEFAULT_TAILSCALE_API, Some(key)).await;
    let member = person.client(0);
    let form = connection(&provider().await, Some("private-fixture"));
    let saved = answer(member.post(service.url(PROVIDERS)).json(&form), 201).await;
    assert_eq!(saved["has_key"], true);
    assert!(!saved.to_string().contains("private-fixture")); // allow-text-assert: proves the saved key is absent from the answer
    assert_eq!(service.get(PROVIDERS).await["providers"], json!([]));
    let id = saved["id"].as_str().unwrap();
    let models = format!("{PROVIDERS}/{id}/models");
    assert_eq!(service.fetch(&models).await.status(), 404);
    let choice = json!({"preferred":{"provider":id,"model":"preferred"},
                        "backup":{"provider":id,"model":"backup"}});
    assert_eq!(
        service
            .send(Method::PUT, MODELS, Some(choice.clone()))
            .await
            .0,
        422
    );
    answer(member.put(service.url(MODELS)).json(&choice), 200).await;
    let failed = answer(read(&service, &member, "preferred"), 502).await;
    assert_eq!(failed["code"], "provider_error");
    assert_eq!(failed["backup"], true);
    let result = answer(read(&service, &member, "backup"), 200).await;
    review_and_commit(&service, &member, &result["found"]).await;

    let suspend = format!("/api/people/{}/access", person.id);
    let body = json!({"version":0, "role":"suspended"});
    assert_eq!(service.send(Method::PUT, &suspend, Some(body)).await.0, 204);
    answer(read(&service, &member, "backup"), 401).await;
    answer(member.get(service.url(&models)), 401).await;
    answer(member.put(service.url(MODELS)).json(&choice), 401).await;
}

async fn review_and_commit(service: &Service, member: &Client, found: &Value) {
    let review = answer(
        member
            .post(service.url("/api/filament/invoices/review/found"))
            .json(found),
        200,
    )
    .await;
    assert_eq!(review["vendor"], Value::Null);
    let line = &review["lines"][0];
    let color = &line["match"]["color"]["id"];
    assert_eq!(color, BASIC_RED);
    assert_eq!(
        service.get("/api/filament/spools").await["counts"]["spools"],
        0
    );
    let purchase = json!({
        "order":review["order"], "on_order":true,
        "lines":[{"name":line["name"],"total":line["total"],"bought_as":"spool",
                  "net_grams":1000,"spools":[{"color_id":color}]}]
    });
    let added = answer(
        member
            .post(service.url("/api/filament/invoices/import"))
            .json(&purchase),
        201,
    )
    .await;
    let code = added["spools"][0]["code"].as_str().unwrap();
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    assert_eq!(spool["seller"], "Fixture store");
    assert_eq!(spool["price"], "19.99");
}

#[tokio::test]
async fn standalone_key_recovery_preserves_shared_services_without_workshop_tables() {
    let old = SettingsKey::from_hex(&"ab".repeat(32)).unwrap();
    let (service, person) =
        local::with_settings(filament_service::DEFAULT_TAILSCALE_API, Some(old)).await;
    let host = provider().await;
    assert_eq!(
        service.post(PROVIDERS, connection(&host, None)).await.0,
        201
    );
    let member = person.client(0);
    let url = service.url(PROVIDERS);
    let form = connection(&host, Some("fixture"));
    answer(member.post(&url).json(&form), 201).await;
    let replace = |force| {
        key_check::checked(
            &service.host_pool,
            SettingsKey::from_hex(&"cd".repeat(32)),
            force,
        )
    };
    assert!(replace(false).await.unwrap().is_none());
    assert_eq!(
        answer(member.get(&url), 200).await["providers"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(replace(true).await.unwrap().is_some());
    let after = answer(member.get(&url), 200).await;
    assert_eq!(
        after["keeps_keys"], false,
        "old running instance must not save keys"
    );
    assert_eq!(after["providers"].as_array().unwrap().len(), 1);
    assert_eq!(after["providers"][0]["shared"], true);
    answer(member.post(&url).json(&form), 409).await;
}

#[tokio::test]
async fn bundled_filament_never_mounts_ai_routes() {
    let service = support::service().await;
    for path in [PROVIDERS, MODELS] {
        assert_eq!(service.fetch(path).await.status(), 404);
    }
}

#[tokio::test]
async fn a_model_change_waiting_for_another_tab_cannot_outlive_its_passkey() -> sqlx::Result<()> {
    let (service, person) = local::with_member().await;
    let (_, shared) = service
        .post(PROVIDERS, connection(&provider().await, None))
        .await;
    let pick = json!({"preferred":{"provider":shared["id"],"model":"first"}});
    let mut other_tab = service.host_pool.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text || ':invoice', 0))")
        .bind(person.id)
        .execute(&mut *other_tab)
        .await?;
    let request = person.client(0).put(service.url(MODELS)).json(&pick);
    let saving = tokio::spawn(request.send());
    // Wait for authentication to complete and the save to queue behind us.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>(
            "select exists (select 1 from pg_locks where not granted and locktype='advisory'
             and pg_backend_pid() = any(pg_blocking_pids(pid)))",
        )
        .fetch_one(&mut *other_tab)
        .await
        .unwrap()
        {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("save queued behind the other tab");
    sqlx::query("delete from passkeys where id=$1")
        .bind(person.passkey)
        .execute(&mut *other_tab)
        .await?;
    other_tab.commit().await?;
    let response = saving.await.unwrap().unwrap();
    assert_eq!(response.status(), 401);
    let saved: i64 = sqlx::query_scalar("select count(*) from ai_model_choices")
        .fetch_one(&service.host_pool)
        .await?;
    assert_eq!(saved, 0);
    Ok(())
}
