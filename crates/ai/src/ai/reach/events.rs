//! A streamed answer, as ChatGPT's plan route sends a model's response: server-sent events, each a
//! JSON object with a `type`. Only how it ends is kept: `response.completed` carries the whole
//! response; `response.failed` and `error` say why it failed, as a failed answer's body does.

use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use reqwest::header::HeaderMap;
use serde_json::Value;

use super::Answer;
use super::Failure;

/// Whether the answer is a stream of events.
pub fn streamed(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.trim_start().starts_with("text/event-stream"))
}

/// The answer the stream `body` ends with. A response that stopped short is no answer at all.
pub fn answer(status: StatusCode, body: &[u8]) -> Result<Answer, Failure> {
    if !status.is_success() {
        let body = serde_json::from_slice(body).unwrap_or(Value::Null);
        return Ok(Answer { status, body });
    }
    let text = std::str::from_utf8(body).map_err(|_not_utf8| Failure::Reply)?;
    let last = events(text)
        .into_iter()
        .rev()
        .find_map(|event| ending(&event));
    last.unwrap_or(Err(Failure::Reply))
}

/// What `event` says about how the response ended, if it is an ending.
fn ending(event: &Value) -> Option<Result<Answer, Failure>> {
    let answer = |status, body: &Value| {
        Some(Ok(Answer {
            status,
            body: body.clone(),
        }))
    };
    match event.get("type")?.as_str()? {
        "response.completed" => answer(StatusCode::OK, event.get("response")?),
        "response.failed" => answer(StatusCode::BAD_GATEWAY, event.get("response")?),
        "error" => answer(StatusCode::BAD_GATEWAY, event),
        other => stopped_short(other),
    }
}

/// A response that ended without its answer: no answer at all.
fn stopped_short(kind: &str) -> Option<Result<Answer, Failure>> {
    (kind == "response.incomplete").then_some(Err(Failure::Reply))
}

/// Each event's data, as JSON; data that is not JSON is passed over.
fn events(text: &str) -> Vec<Value> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.split("\n\n")
        .filter_map(|block| {
            let data: Vec<&str> = block
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim_start)
                .collect();
            serde_json::from_str(&data.join("\n")).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ended(body: &str) -> Result<Answer, Failure> {
        answer(StatusCode::OK, body.as_bytes())
    }

    #[test]
    fn a_completed_stream_answers_its_response() {
        let body = "event: response.created\ndata: {\"type\":\"response.created\"}\n\n\
event: response.completed\r\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"r\"}}\r\n\r\n\
data: [DONE]\n\n";
        let answer = ended(body).expect("answer");
        assert_eq!(answer.status, StatusCode::OK);
        assert_eq!(answer.body, json!({ "id": "r" }));
    }

    #[test]
    fn a_failed_stream_answers_why_as_a_failure() {
        let failed = "data: {\"type\":\"response.failed\",\"response\":{\"error\":\
{\"code\":\"subscription_sharing_usage_limit_exceeded\"}}}\n\n";
        let answer = ended(failed).expect("answer");
        assert_eq!(answer.status, StatusCode::BAD_GATEWAY);
        assert_eq!(
            answer.body.pointer("/error/code"),
            Some(&json!("subscription_sharing_usage_limit_exceeded"))
        );
        let error = ended("data: {\"type\":\"error\",\"code\":\"x\"}\n\n").expect("answer");
        assert_eq!(error.body["code"], "x");
    }

    #[test]
    fn a_stream_that_stops_short_is_no_answer() {
        let bare = "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"r\"}}\r\r";
        assert_eq!(ended(bare).expect("answer").body, json!({ "id": "r" }));
        let incomplete = "data: {\"type\":\"response.incomplete\",\"response\":{}}\n\n";
        for body in ["", "data: {\"type\":\"response.created\"}\n\n", incomplete] {
            assert_eq!(ended(body).err(), Some(Failure::Reply), "{body}");
        }
        assert_eq!(
            answer(StatusCode::OK, &[0xff, 0xfe]).err(),
            Some(Failure::Reply)
        );
    }

    #[test]
    fn a_refused_stream_keeps_its_status_and_body() {
        let answer = answer(StatusCode::UNAUTHORIZED, b"{\"detail\":\"no\"}").expect("answer");
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
        assert_eq!(answer.body, json!({ "detail": "no" }));
        assert!(!streamed(&HeaderMap::new()));
    }
}
