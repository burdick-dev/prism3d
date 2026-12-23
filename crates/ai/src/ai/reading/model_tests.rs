use filament::invoice::ai::Content;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

use super::found;
use super::refused;
use crate::ai::provider::Kind;
use crate::ai::reach::Answer;
use crate::ai::reach::Failure;

#[test]
fn a_moved_shared_provider_no_longer_matches_the_selected_model() {
    let chosen = super::Held {
        role: "preferred".into(),
        provider: uuid::Uuid::new_v4(),
        kind: Kind::OpenaiCompatible,
        address: Some("http://original/v1".into()),
        shared: true,
        model: "reader".into(),
    };
    let moved = super::Saved {
        id: chosen.provider,
        owner: None,
        kind: chosen.kind,
        address: Some("http://replacement/v1".into()),
        confirmed_host: Some("replacement".into()),
        sealed_key: None,
        updated_at: sqlx::types::chrono::Utc::now(),
    };
    let stopped = super::selected_provider(&chosen, Some(moved)).unwrap_err();
    assert_eq!(stopped.response(true).status(), StatusCode::CONFLICT);
}

fn photo() -> Content {
    Content::Image {
        media_type: "image/png",
        data: vec![1],
    }
}

fn answer(status: StatusCode, body: Value) -> Answer {
    Answer { status, body }
}

#[test]
fn a_refusal_says_whether_it_was_the_key_the_file_or_the_provider() {
    let about_images =
        json!({ "error": { "message": "This model does not support image input." } });
    let text = Content::Text("words".to_string());
    let cases = [
        (
            Kind::Anthropic,
            &photo(),
            answer(StatusCode::OK, Value::Null),
            Ok(()),
        ),
        (
            Kind::Openai,
            &photo(),
            answer(StatusCode::UNAUTHORIZED, Value::Null),
            Err(Failure::Key),
        ),
        (
            Kind::Gemini,
            &photo(),
            answer(StatusCode::FORBIDDEN, Value::Null),
            Err(Failure::Key),
        ),
        (
            Kind::Xai,
            &photo(),
            answer(StatusCode::BAD_REQUEST, about_images.clone()),
            Err(Failure::FileRefused),
        ),
        (
            Kind::Xai,
            &text,
            answer(StatusCode::BAD_REQUEST, about_images.clone()),
            Err(Failure::Status),
        ),
        (
            Kind::Xai,
            &photo(),
            answer(
                StatusCode::BAD_REQUEST,
                json!({ "error": "model not found" }),
            ),
            Err(Failure::Status),
        ),
        (
            Kind::Xai,
            &photo(),
            answer(StatusCode::INTERNAL_SERVER_ERROR, about_images),
            Err(Failure::Status),
        ),
    ];
    for (kind, content, answer, expected) in cases {
        assert_eq!(
            refused(kind, content, &answer),
            expected,
            "{kind:?} {answer:?}"
        );
    }
}

#[test]
fn a_chatgpt_plan_says_why_it_refused_before_its_status_does() {
    let spent = json!({ "error": { "code": "subscription_sharing_usage_limit_exceeded" } });
    let answer = answer(StatusCode::BAD_GATEWAY, spent);
    assert_eq!(
        refused(Kind::Chatgpt, &photo(), &answer),
        Err(Failure::UsageLimit)
    );
    assert_eq!(
        refused(Kind::Openai, &photo(), &answer),
        Err(Failure::Status)
    );
}

#[test]
fn an_answer_is_found_inside_a_code_fence_or_not_at_all() {
    let fenced = "Here it is:\n```json\n{\"purchase\": false}\n```";
    assert_eq!(found(fenced).map(|found| found.purchase), Some(false));
    assert!(found("no braces").is_none());
    assert!(found("} backwards {").is_none());
    assert!(found("{\"purchase\": \"yes\"}").is_none());
}

#[tokio::test]
async fn a_key_that_cannot_be_used_fails_with_a_code_the_screen_shows() {
    use super::Failed;
    use crate::error::ApiError;

    let body = |failed: Failed| async {
        let response = failed.response(true);
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .expect("body");
        (
            status,
            serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
        )
    };
    let sign_in = ApiError::Upstream {
        code: "sign_in_again",
        reason: "Sign in again.",
    };
    let (status, read) = body(Failed::from(sign_in)).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        read,
        json!({ "code": "sign_in_again", "error": "Sign in again.", "backup": true })
    );
    let (status, read) = body(Failed::from(crate::ai::http::NO_SETTINGS_KEY_ERROR)).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(read["code"], "no_settings_key");
    assert_eq!(read["backup"], true);
    let other = ApiError::CodedConflict {
        code: "provider_changed",
        reason: "The provider changed.",
    };
    let (status, read) = body(Failed::from(other)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(read["code"], "provider_changed");
    assert_eq!(read.get("backup"), None);
    let (status, _) = body(Failed::from(ApiError::Status(StatusCode::NOT_FOUND))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
