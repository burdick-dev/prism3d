use filament::invoice::ai::Content;
use serde_json::Value;
use serde_json::json;

use super::body;
use super::text;
use super::url;
use crate::ai::provider::Kind;
use crate::ai::reach::Failure;
use crate::ai::reach::Reach;

fn scan() -> Content {
    Content::Pdf(b"%PDF-1.7".to_vec())
}

#[test]
fn a_pdf_with_no_text_goes_only_to_providers_that_take_pdfs() {
    let pdf = "JVBERi0xLjc=";
    let anthropic = body(Kind::Anthropic, "m", &scan()).expect("body");
    assert_eq!(
        anthropic["messages"][0]["content"][0]["source"],
        json!({ "type": "base64", "media_type": "application/pdf", "data": pdf })
    );
    for kind in [Kind::Openai, Kind::Chatgpt] {
        let responses = body(kind, "m", &scan()).expect("body");
        let file = &responses["input"][0]["content"][0];
        assert_eq!(file["type"], "input_file");
        assert_eq!(
            file["file_data"],
            format!("data:application/pdf;base64,{pdf}")
        );
    }
    let gemini = body(Kind::Gemini, "m", &scan()).expect("body");
    assert_eq!(
        gemini["contents"][0]["parts"][0]["inline_data"]["mime_type"],
        "application/pdf"
    );
    for kind in [Kind::Xai, Kind::OpenaiCompatible] {
        assert_eq!(body(kind, "m", &scan()).err(), Some(Failure::FileRefused));
    }
}

#[test]
fn text_is_sent_as_text_to_every_provider() {
    let content = Content::Text("PolyTerra PLA".to_string());
    let sent = |kind| body(kind, "m", &content).expect("body");
    assert_eq!(
        sent(Kind::Anthropic)["messages"][0]["content"][0]["text"],
        "PolyTerra PLA"
    );
    assert_eq!(
        sent(Kind::Openai)["input"][0]["content"][0]["type"],
        "input_text"
    );
    assert_eq!(sent(Kind::Openai)["stream"], false);
    assert_eq!(sent(Kind::Chatgpt)["stream"], true);
    assert_eq!(
        sent(Kind::Gemini)["contents"][0]["parts"][0]["text"],
        "PolyTerra PLA"
    );
    assert_eq!(sent(Kind::Xai)["messages"][1]["content"][0]["type"], "text");
}

#[test]
fn each_provider_is_asked_at_its_own_address() {
    let endpoints = Reach::default().endpoints;
    let at = |kind, address| url(&endpoints, kind, address, "gemini/3 pro").expect("url");
    assert_eq!(
        at(Kind::Gemini, None).0,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini%2F3%20pro:generateContent"
    );
    assert_eq!(
        at(Kind::Chatgpt, None).0,
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        at(
            Kind::OpenaiCompatible,
            Some(("http://ollama:11434/v1", true))
        ),
        ("http://ollama:11434/v1/chat/completions".to_string(), true)
    );
    assert_eq!(
        url(&endpoints, Kind::OpenaiCompatible, None, "m").err(),
        Some(Failure::Unreachable)
    );
    let mut broken = endpoints.clone();
    broken.gemini = "not an address".to_string();
    assert_eq!(
        url(&broken, Kind::Gemini, None, "m").err(),
        Some(Failure::Unreachable)
    );
}

#[test]
fn an_address_with_no_path_to_add_a_model_to_is_unreachable() {
    let mut pathless = Reach::default().endpoints;
    pathless.gemini = "mailto:models@gemini.example".to_string();
    assert_eq!(
        url(&pathless, Kind::Gemini, None, "m").err(),
        Some(Failure::Unreachable)
    );
}

#[test]
fn an_answer_gives_its_text_only_when_it_finished() {
    let anthropic = |stop: &str| {
        json!({ "stop_reason": stop, "content": [
            { "type": "thinking", "thinking": "" }, { "type": "text", "text": "{}" }] })
    };
    assert_eq!(
        text(Kind::Anthropic, &anthropic("end_turn")).as_deref(),
        Some("{}")
    );
    assert_eq!(text(Kind::Anthropic, &anthropic("refusal")), None);
    let empty = json!({ "stop_reason": "end_turn", "content": [] });
    assert_eq!(text(Kind::Anthropic, &empty), None);
    let output = json!({ "output": [{ "type": "reasoning" },
        { "type": "message", "content": [{ "type": "output_text", "text": "{}" }] }] });
    assert_eq!(text(Kind::Openai, &output).as_deref(), Some("{}"));
    let gemini =
        json!({ "candidates": [{ "content": { "parts": [{ "text": "{" }, { "text": "}" }] } }] });
    assert_eq!(text(Kind::Gemini, &gemini).as_deref(), Some("{}"));
    let chat = json!({ "choices": [{ "message": { "content": "{}" } }] });
    assert_eq!(text(Kind::Xai, &chat).as_deref(), Some("{}"));
    for kind in [Kind::Openai, Kind::Gemini, Kind::OpenaiCompatible] {
        assert_eq!(text(kind, &Value::Null), None);
    }
}
