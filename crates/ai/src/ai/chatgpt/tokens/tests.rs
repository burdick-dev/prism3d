use axum::http::StatusCode;
use serde_json::json;

use super::Grant;
use super::SignInFailure;
use super::checked;
use super::issued;
use crate::ai::chatgpt::sign_in::Refusal;
use crate::ai::reach::Answer;
use crate::ai::reach::Reach;

#[test]
fn an_answer_that_does_not_hold_tokens_refuses_the_sign_in() {
    let answer = Answer {
        status: StatusCode::OK,
        body: json!({ "access_token": 7 }),
    };
    assert_eq!(issued(&answer).err(), Some(Refusal::Refused));
}

#[test]
fn an_answer_naming_a_spent_code_says_the_sign_in_expired() {
    let answer = Answer {
        status: StatusCode::BAD_REQUEST,
        body: json!({ "error": "invalid_grant" }),
    };
    assert_eq!(issued(&answer).err(), Some(Refusal::Expired));
}

#[tokio::test]
async fn an_id_token_that_is_not_a_token_is_refused_without_asking_for_keys() {
    // No server stands at this address: a refusal, and not an unreachable one, shows none was
    // asked.
    let mut reach = Reach::default();
    reach.endpoints.chatgpt_auth = "http://127.0.0.1:9".to_string();
    let grant = Grant {
        client_id: "prism3d-fixture",
        code: "code",
        verifier: "verifier",
        nonce: "nonce",
    };
    let refused = checked(&reach, "not a token", &grant).await;
    assert!(matches!(
        refused,
        Err(SignInFailure::Refusal(Refusal::Refused))
    ));
}
