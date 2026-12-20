use filament::invoice::ai::Content;
use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

use super::found;
use super::refused;
use crate::ai::provider::Kind;
use crate::ai::reach::Answer;
use crate::ai::reach::Failure;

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
