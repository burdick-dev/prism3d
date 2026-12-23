use std::collections::HashSet;
use std::net::SocketAddr;

use url::Url;

use super::Failure;
use super::Network;
use super::Reach;
use super::allowed;
use super::plain_http_allowed;
use super::read;
use super::redirect;
use super::same_origin;

fn at(text: &str) -> SocketAddr {
    text.parse().expect("a socket address")
}

#[test]
fn a_public_name_may_not_lead_to_a_private_address() {
    let public = [at("93.184.216.34:443"), at("[2606:2800:220:1::1]:443")];
    assert_eq!(allowed(&public, Network::Public), Ok(()));
    for private in [
        "10.0.0.5:443",
        "127.0.0.1:443",
        "0.0.0.0:443",
        "224.0.0.1:443",
        "[::1]:443",
        "[::ffff:192.168.1.2]:443",
        "[::]:443",
    ] {
        let found = [at("93.184.216.34:443"), at(private)];
        assert_eq!(
            allowed(&found, Network::Public),
            Err(Failure::Private),
            "{private}"
        );
        assert_eq!(allowed(&found, Network::Trusted), Ok(()), "{private}");
    }
}

#[test]
fn shared_model_discovery_and_execution_stay_local_even_over_https() {
    let shared = Network::provider(true, None);
    let private = at("192.168.1.20:443");
    let public = at("93.184.216.34:443");
    assert_eq!(allowed(&[private, at("[fd00::1]:443")], shared), Ok(()));
    assert_eq!(allowed(&[], shared), Err(Failure::Unreachable));
    assert_eq!(allowed(&[public], shared), Err(Failure::NotLocal));
    assert_eq!(allowed(&[private, public], shared), Err(Failure::NotLocal));
    assert_eq!(allowed(&[public], Network::provider(false, None)), Ok(()));
    assert_eq!(
        allowed(&[private], Network::provider(true, Some("fixture"))),
        Ok(())
    );
}

#[test]
fn plain_http_reaches_only_private_addresses() {
    let http = Url::parse("http://ollama:11434/v1").expect("url");
    let https = Url::parse("https://ollama:11434/v1").expect("url");
    let private = [at("192.168.1.20:11434"), at("[fd00::20]:11434")];
    let mixed = [at("192.168.1.20:11434"), at("93.184.216.34:11434")];
    assert_eq!(plain_http_allowed(&http, &private), Ok(()));
    assert_eq!(plain_http_allowed(&http, &mixed), Err(Failure::PublicHttp));
    assert_eq!(
        plain_http_allowed(&http, &[at("93.184.216.34:11434")]),
        Err(Failure::PublicHttp)
    );
    assert_eq!(plain_http_allowed(&https, &mixed), Ok(()));
}

#[test]
fn a_redirect_stays_on_its_scheme_host_and_port() {
    let from = Url::parse("https://openrouter.ai/api/v1/models").expect("url");
    let next = |text: &str| Url::parse(text).expect("url");
    assert!(same_origin(&from, &next("https://openrouter.ai/v1/models")));
    assert!(same_origin(&from, &next("https://openrouter.ai:443/x")));
    for elsewhere in [
        "http://openrouter.ai/api/v1/models",
        "https://evil.example/api/v1/models",
        "https://openrouter.ai:8443/api/v1/models",
        "https://api.openrouter.ai/api/v1/models",
    ] {
        assert!(!same_origin(&from, &next(elsewhere)), "{elsewhere}");
    }
}

#[test]
fn each_failure_has_its_own_code_and_a_message() {
    let all = [
        Failure::Unreachable,
        Failure::Timeout,
        Failure::Redirect,
        Failure::Private,
        Failure::PublicHttp,
        Failure::NotLocal,
        Failure::Key,
        Failure::Status,
        Failure::Answer,
        Failure::PlanNotShared,
        Failure::UsageLimit,
        Failure::SignInAgain,
    ];
    let codes: HashSet<_> = all.iter().map(|failure| failure.code()).collect();
    assert_eq!(codes.len(), all.len());
    assert!(all.iter().all(|failure| failure.message().ends_with('.')));
}

#[test]
fn the_native_providers_are_reached_over_https_within_limits() {
    let reach = Reach::default();
    let endpoints = [
        reach.endpoints.anthropic,
        reach.endpoints.openai,
        reach.endpoints.gemini,
        reach.endpoints.xai,
        reach.endpoints.chatgpt_auth,
    ];
    for endpoint in endpoints {
        let url = reqwest::Url::parse(&endpoint).expect("an address");
        assert_eq!(url.scheme(), "https", "{endpoint}");
    }
    assert_eq!(reach.timeout.as_secs(), 30);
    assert_eq!(reach.most_bytes, 8 * 1024 * 1024);
}

fn response(status: u16, body: Vec<u8>) -> reqwest::Response {
    let answer = axum::http::Response::builder()
        .status(status)
        .body(body)
        .expect("a response");
    reqwest::Response::from(answer)
}

#[tokio::test]
async fn an_empty_answer_reads_as_null_and_a_large_failure_keeps_its_status() {
    let empty = read(response(200, Vec::new()), 16)
        .await
        .expect("an answer");
    assert_eq!(empty.body, serde_json::Value::Null);
    assert_eq!(
        read(response(200, b"not json".to_vec()), 16).await.err(),
        Some(Failure::Answer)
    );
    let large = read(response(401, vec![b'x'; 64]), 16)
        .await
        .expect("an answer");
    assert_eq!(large.status.as_u16(), 401);
    assert_eq!(large.body, serde_json::Value::Null);
    assert_eq!(
        read(response(200, vec![b'1'; 64]), 16).await.err(),
        Some(Failure::Answer)
    );
}

#[test]
fn a_redirect_to_what_is_not_an_address_is_refused() {
    let from = Url::parse("https://api.example/v1/models").expect("url");
    let answer = axum::http::Response::builder()
        .status(302)
        .header("location", "https://[")
        .body("")
        .expect("an answer");
    assert_eq!(redirect(&from, &answer.into()), Err(Failure::Redirect));
}
