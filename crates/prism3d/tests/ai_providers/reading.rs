//! Reading an invoice with a person's chosen model (ADR 0026, ADR 0027): the preferred model, the
//! backup when the page asks for it, only the person's own choices, and why a model failed.

use reqwest::StatusCode;
use reqwest::header;
use serde_json::Value;
use serde_json::json;

use crate::KEY;
use crate::Workshop;
use crate::anthropic;
use crate::common;
use crate::settings_key;

/// The first bytes of a PNG, which is read as a photo and, not decoding, sent as it is.
const PHOTO: &[u8] = b"\x89PNG\r\n\x1a\n not really a photo";

/// A saved email from a seller with no parser.
const EMAIL: &[u8] = b"From: Orders <orders@example.com>\r\nSubject: Order PM-1\r\n\
Content-Type: text/plain\r\n\r\nPolyTerra PLA Charcoal Black x2 39.98\r\n";

impl Workshop {
    /// `file`, read by `cookie`'s `role` model, sent as `kind`.
    async fn read_as(
        &self,
        cookie: &str,
        role: &str,
        file: &[u8],
        kind: &str,
    ) -> (StatusCode, Value) {
        let url = self
            .url
            .replace("/providers", &format!("/invoices/read?model={role}"));
        let response = common::client()
            .post(url)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, kind)
            .body(file.to_vec())
            .send()
            .await
            .expect("reach the invoice reader");
        let status = response.status();
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn read(&self, cookie: &str, role: &str, file: &[u8]) -> (StatusCode, Value) {
        self.read_as(cookie, role, file, "application/octet-stream")
            .await
    }

    /// Chooses `preferred` and `backup` on `provider` for `cookie`'s profile.
    async fn choose(&self, cookie: &str, provider: &Value, preferred: &str, backup: Option<&str>) {
        let pick = |model: &str| json!({ "provider": provider["id"], "model": model });
        let picks = json!({ "preferred": pick(preferred), "backup": backup.map(pick) });
        let (status, _) = self.invoice_models(cookie, Some(picks)).await;
        assert_eq!(status, StatusCode::OK);
    }
}

/// A workshop with Ada signed in and a local server connected.
async fn local(pool: &sqlx::PgPool) -> (Workshop, String, Value) {
    let workshop = Workshop::new(pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, local) = workshop.add(&ada, workshop.local("v1", None)).await;
    (workshop, ada, local)
}

fn seller(read: &Value) -> &str {
    read["found"]["seller"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn the_preferred_model_reads_a_photo_as_an_image_and_an_email_as_its_text() {
    let db = common::database().await;
    let (workshop, ada, local) = local(&db.pool).await;
    workshop.choose(&ada, &local, "qwen3-vl", None).await;
    let (status, read) = workshop.read(&ada, "preferred", PHOTO).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(seller(&read), "image/png");
    assert_eq!(read["found"]["lines"][0]["name"], "PolyTerra PLA");
    assert_eq!(read["found"]["purchase"], true);
    let (_, read) = workshop.read(&ada, "preferred", EMAIL).await;
    assert_eq!(seller(&read), "text:From: orders@example.com");
}

#[tokio::test]
async fn each_native_provider_is_asked_in_its_own_way() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    for (kind, model) in [
        ("anthropic", "claude-sonnet-5-5"),
        ("openai", "gpt-5"),
        ("gemini", "gemini-3-pro"),
        ("xai", "grok-4"),
    ] {
        let (status, provider) = workshop
            .add(&ada, json!({ "kind": kind, "key": KEY }))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{kind}: {provider}");
        workshop.choose(&ada, &provider, model, None).await;
        let (status, read) = workshop.read(&ada, "preferred", PHOTO).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {read}");
        assert_eq!(seller(&read), "image/png", "{kind}");
    }
}

#[tokio::test]
async fn a_failed_preferred_model_says_whether_a_backup_is_left_to_try() {
    let db = common::database().await;
    let (workshop, ada, local) = local(&db.pool).await;
    workshop
        .choose(&ada, &local, "broken", Some("qwen3-vl"))
        .await;
    let (status, failed) = workshop.read(&ada, "preferred", PHOTO).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(failed["code"], "provider_error");
    assert_eq!(failed["backup"], true);
    let (status, read) = workshop.read(&ada, "backup", PHOTO).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seller(&read), "image/png");

    workshop
        .choose(&ada, &local, "babble", Some("broken"))
        .await;
    let (status, failed) = workshop.read(&ada, "preferred", PHOTO).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(failed["code"], "unreadable_answer");
    let (_, failed) = workshop.read(&ada, "backup", PHOTO).await;
    assert_eq!(failed["backup"], false);
}

#[tokio::test]
async fn a_model_that_takes_no_images_says_so() {
    let db = common::database().await;
    let (workshop, ada, local) = local(&db.pool).await;
    workshop.choose(&ada, &local, "blind", None).await;
    let (status, failed) = workshop.read(&ada, "preferred", PHOTO).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(failed["code"], "file_refused");
    assert_eq!(failed["backup"], false);
    let (status, _) = workshop.read(&ada, "preferred", EMAIL).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_file_with_no_purchase_or_no_items_is_not_a_failure() {
    let db = common::database().await;
    let (workshop, ada, local) = local(&db.pool).await;
    for (model, code) in [("empty", "no_purchase"), ("bare", "no_items")] {
        workshop.choose(&ada, &local, model, Some("qwen3-vl")).await;
        let (status, read) = workshop.read(&ada, "preferred", PHOTO).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{model}");
        assert_eq!(read["code"], code);
    }
}

#[tokio::test]
async fn only_the_callers_own_choices_are_used() {
    let db = common::database().await;
    let (workshop, ada, local) = local(&db.pool).await;
    let grace = workshop.person("Grace").await;
    let (_, claude) = workshop.add(&ada, anthropic(Some(KEY))).await;
    workshop
        .choose(&ada, &claude, "claude-sonnet-5-5", None)
        .await;
    for role in ["preferred", "backup"] {
        let (status, read) = workshop.read(&grace, role, PHOTO).await;
        assert_eq!(status, StatusCode::CONFLICT, "{role}");
        assert_eq!(read["code"], "no_model");
    }
    workshop.choose(&grace, &local, "qwen3-vl", None).await;
    let (status, _) = workshop.read(&grace, "preferred", PHOTO).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = workshop.read(&ada, "backup", PHOTO).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_file_is_refused_before_any_model_is_asked() {
    let db = common::database().await;
    let (workshop, ada, local) = local(&db.pool).await;
    workshop.choose(&ada, &local, "qwen3-vl", None).await;
    let (status, _) = workshop.read("", "preferred", PHOTO).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, read) = workshop
        .read_as(&ada, "preferred", PHOTO, "image/png")
        .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(read["code"], "not_octet_stream");
    let (status, read) = workshop.read(&ada, "preferred", b"plain words").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read["code"], "not_supported");
    let large = vec![0; 16 * 1024 * 1024 + 1];
    let (status, read) = workshop.read(&ada, "preferred", &large).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read["code"], "too_large");
    let (status, _) = workshop.read(&ada, "someone", PHOTO).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
