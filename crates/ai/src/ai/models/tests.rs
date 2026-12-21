use serde_json::Value;
use serde_json::json;

use super::Kind;
use super::Model;
use super::anthropic;
use super::gemini;
use super::headers;
use super::openai;
use super::plan_refusal;
use crate::ai::reach::Failure;

fn model(id: &str, name: &str) -> Model {
    Model {
        id: id.to_string(),
        name: name.to_string(),
    }
}

#[test]
fn anthropic_names_each_model_by_its_display_name_or_id() {
    let answer = json!({ "data": [
        { "id": "claude-opus-5-5", "display_name": "Claude Opus 5.5",
          "capabilities": { "image_input": { "supported": true } } },
        { "id": "text-only", "display_name": "",
          "capabilities": { "image_input": { "supported": false } } },
        { "id": "older" },
        { "display_name": "No id" },
    ], "has_more": false });
    assert_eq!(
        anthropic(&answer),
        Some(vec![
            model("claude-opus-5-5", "Claude Opus 5.5"),
            model("text-only", "text-only"),
            model("older", "older"),
        ])
    );
}

#[test]
fn an_openai_list_names_each_model_by_its_id_or_name() {
    let answer = json!({ "object": "list", "data": [
        { "id": "gpt-5", "object": "model" },
        { "id": "qwen/qwen3-vl", "name": "Qwen: Qwen3 VL" },
    ] });
    assert_eq!(
        openai(&answer),
        Some(vec![
            model("gpt-5", "gpt-5"),
            model("qwen/qwen3-vl", "Qwen: Qwen3 VL"),
        ])
    );
}

#[test]
fn gemini_lists_only_models_that_generate_content() {
    let answer = json!({ "models": [
        { "name": "models/gemini-3-pro", "displayName": "Gemini 3 Pro",
          "supportedGenerationMethods": ["generateContent", "countTokens"] },
        { "name": "models/text-embedding-005", "displayName": "Embedding",
          "supportedGenerationMethods": ["embedContent"] },
        { "name": "models/no-methods" },
    ] });
    assert_eq!(
        gemini(&answer),
        Some(vec![model("gemini-3-pro", "Gemini 3 Pro")])
    );
}

#[test]
fn an_answer_without_a_list_is_not_a_list_of_models() {
    for answer in [json!({}), json!({ "data": "none" }), json!([])] {
        assert_eq!(openai(&answer), None);
        assert_eq!(anthropic(&answer), None);
    }
    assert_eq!(gemini(&json!({ "data": [] })), None);
}

#[test]
fn each_provider_is_sent_its_key_its_own_way_and_marked_sensitive() {
    let sent = headers(Kind::Anthropic, Some("k")).expect("headers");
    assert_eq!(sent["x-api-key"], "k");
    assert!(sent["x-api-key"].is_sensitive());
    assert_eq!(sent["anthropic-version"], "2026-10-21");
    assert!(!sent["anthropic-version"].is_sensitive());
    let sent = headers(Kind::Gemini, Some("k")).expect("headers");
    assert_eq!(sent["x-goog-api-key"], "k");
    for kind in [Kind::Openai, Kind::Xai, Kind::OpenaiCompatible] {
        let sent = headers(kind, Some("k")).expect("headers");
        assert_eq!(sent["authorization"], "Bearer k");
        assert!(sent["authorization"].is_sensitive());
    }
    assert!(
        headers(Kind::OpenaiCompatible, None)
            .expect("headers")
            .is_empty()
    );
}

#[test]
fn a_chatgpt_plan_says_why_it_refused() {
    use reqwest::StatusCode;

    use crate::ai::reach::Answer;
    let answer = |status, body| Answer { status, body };
    let limit = json!({ "error": { "code": "subscription_sharing_usage_limit_exceeded" } });
    let unshared = json!({ "code": "subscription_sharing_user_not_eligible" });
    let cases = [
        (
            answer(StatusCode::TOO_MANY_REQUESTS, limit),
            Some(Failure::UsageLimit),
        ),
        (
            answer(StatusCode::FORBIDDEN, unshared),
            Some(Failure::PlanNotShared),
        ),
        (
            answer(StatusCode::UNAUTHORIZED, Value::Null),
            Some(Failure::SignInAgain),
        ),
        (answer(StatusCode::INTERNAL_SERVER_ERROR, Value::Null), None),
    ];
    for (answer, expected) in cases {
        assert_eq!(plan_refusal(&answer), expected, "{answer:?}");
    }
}
