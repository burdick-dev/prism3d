use url::Url;
use uuid::Uuid;

use super::*;

fn host(client_id: Option<&str>) -> Host {
    Host {
        host_id: Uuid::from_u128(7),
        client_id: client_id.map(String::from),
    }
}

fn query(address: &str) -> Vec<(String, String)> {
    let url = Url::parse(address).expect("an address");
    url.query_pairs()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}

fn named<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

#[test]
fn a_first_sign_in_registers_prism3d_by_name() {
    let host = host(None);
    let pending = Pending::new(&host, None);
    let address = authorize_url("https://auth.example", &host, &pending).expect("an address");
    let url = Url::parse(&address).expect("a URL");
    assert_eq!(url.origin().ascii_serialization(), "https://auth.example");
    assert_eq!(url.path(), "/api/accounts/authorize");
    let pairs = query(&address);
    assert_eq!(named(&pairs, "client_id"), Some("dynamic_agent_client"));
    assert_eq!(named(&pairs, "agent_name_hint"), Some("Prism3D"));
    assert_eq!(
        named(&pairs, "ext_agent_host_id"),
        Some("urn:uuid:00000000-0000-0000-0000-000000000007")
    );
    assert_eq!(named(&pairs, "redirect_uri"), Some(REDIRECT_URI));
    assert_eq!(named(&pairs, "resource"), Some(RESOURCE));
    assert!(
        named(&pairs, "scope")
            .expect("a scope")
            .contains(PLAN_SCOPE)
    );
    assert_eq!(named(&pairs, "state"), Some(pending.state.as_str()));
    assert_eq!(named(&pairs, "nonce"), Some(pending.nonce.as_str()));
    assert_eq!(named(&pairs, "code_challenge_method"), Some("S256"));
    let challenge = named(&pairs, "code_challenge").expect("a challenge");
    assert_ne!(challenge, pending.verifier);
}

#[test]
fn a_later_sign_in_names_the_client_id_it_was_issued() {
    let host = host(Some("oaiapp_1"));
    let pending = Pending::new(&host, None);
    let address = authorize_url("https://auth.example", &host, &pending).expect("an address");
    let pairs = query(&address);
    assert_eq!(named(&pairs, "client_id"), Some("oaiapp_1"));
    assert_eq!(named(&pairs, "agent_name_hint"), None);
}

#[test]
fn each_sign_in_has_its_own_secrets() {
    let one = Pending::new(&host(None), None);
    let two = Pending::new(&host(None), None);
    assert_ne!(one.state, two.state);
    assert_ne!(one.verifier, two.verifier);
    assert_ne!(one.nonce, two.nonce);
    assert_ne!(one.state, one.verifier);
}

#[test]
fn the_pasted_address_brings_its_code_and_state() {
    let pasted =
        " http://127.0.0.1:1455/auth/callback?code=c1&scope=s&state=st&client_id=oaiapp_1 ";
    assert_eq!(
        callback(pasted),
        Ok(Callback {
            code: "c1".into(),
            state: "st".into(),
            client_id: Some("oaiapp_1".into()),
        })
    );
    let wrong = [
        "",
        "not an address",
        "http://127.0.0.1:1455/auth/callback",
        "http://127.0.0.1:1455/auth/callback?code=c1",
        "http://127.0.0.1:1455/auth/callback?state=st",
    ];
    for pasted in wrong {
        assert_eq!(callback(pasted), Err(Refusal::WrongAddress), "{pasted}");
    }
    let declined = "http://127.0.0.1:1455/auth/callback?error=access_denied&state=st";
    assert_eq!(callback(declined), Err(Refusal::Refused));
}

#[test]
fn the_sign_in_finishes_as_the_client_id_issued() {
    let callback = |client_id: Option<&str>| Callback {
        code: "c".into(),
        state: "s".into(),
        client_id: client_id.map(String::from),
    };
    let first = Pending::new(&host(None), None);
    let later = Pending::new(&host(Some("oaiapp_1")), None);
    assert_eq!(
        client_id(&first, &callback(Some("oaiapp_2"))).as_deref(),
        Ok("oaiapp_2")
    );
    assert_eq!(
        client_id(&first, &callback(None)),
        Err(Refusal::WrongAddress)
    );
    assert_eq!(
        client_id(&later, &callback(None)).as_deref(),
        Ok("oaiapp_1")
    );
    assert_eq!(
        client_id(&later, &callback(Some("oaiapp_1"))).as_deref(),
        Ok("oaiapp_1")
    );
    assert_eq!(
        client_id(&later, &callback(Some("oaiapp_2"))),
        Err(Refusal::Refused)
    );
}

#[test]
fn a_wrong_address_is_the_persons_to_fix_and_the_rest_are_chatgpts_answer() {
    assert!(matches!(
        Refusal::WrongAddress.error(),
        crate::error::ApiError::Refused(_)
    ));
    for refusal in [Refusal::Expired, Refusal::Refused] {
        let error = refusal.error();
        assert!(
            matches!(error, crate::error::ApiError::Upstream { code, .. } if code == refusal.code())
        );
    }
    let all = [Refusal::WrongAddress, Refusal::Expired, Refusal::Refused];
    let codes: std::collections::HashSet<_> = all.iter().map(|refusal| refusal.code()).collect();
    assert_eq!(codes.len(), all.len());
    assert!(all.iter().all(|refusal| refusal.message().ends_with('.')));
    assert!(
        all.iter()
            .all(|refusal| !refusal.message().contains("saved"))
    );
}
