use super::*;

#[test]
fn a_host_on_the_network_needs_confirming_and_may_use_plain_http() {
    for sent in [
        "http://ollama:11434",
        "http://studio.local:1234/",
        "http://192.168.1.20:11434",
        "http://100.101.102.103:11434",
        "http://[fd00::5]:8000",
        "http://localhost:11434",
    ] {
        assert_eq!(address(sent, None), Err(Refusal::ConfirmHost), "{sent}");
    }
    assert_eq!(
        address("http://ollama:11434/", Some(" Ollama:11434 ")),
        Ok(Address {
            url: "http://ollama:11434".to_string(),
            host: "ollama:11434".to_string(),
            confirmed: Some("ollama:11434".to_string()),
        })
    );
    // Confirming one host does not confirm another, nor another port on it.
    assert_eq!(
        address("http://ollama:11435", Some("ollama:11434")),
        Err(Refusal::ConfirmHost)
    );
}

#[test]
fn a_public_host_uses_https_and_needs_no_confirming() {
    assert_eq!(
        address("http://openrouter.ai/api/v1", None),
        Err(Refusal::PlainHttp)
    );
    assert_eq!(
        address("http://8.8.8.8:11434", Some("8.8.8.8:11434")),
        Err(Refusal::PlainHttp),
        "confirming a public host does not allow plain HTTP"
    );
    assert_eq!(
        address("https://openrouter.ai/api/v1/", Some("openrouter.ai")),
        Ok(Address {
            url: "https://openrouter.ai/api/v1".to_string(),
            host: "openrouter.ai".to_string(),
            confirmed: None,
        })
    );
}

#[test]
fn an_address_is_a_scheme_a_host_a_port_and_a_path() {
    for (sent, refusal) in [
        ("ollama:11434", Refusal::Address),
        ("ftp://vllm.example.com", Refusal::Address),
        ("not an address", Refusal::Address),
        ("https://user:secret@vllm.example.com", Refusal::Parts),
        ("https://vllm.example.com/v1?key=1", Refusal::Parts),
        ("https://vllm.example.com/v1#top", Refusal::Parts),
    ] {
        assert_eq!(address(sent, None), Err(refusal), "{sent}");
    }
}

#[test]
fn only_an_openai_compatible_provider_takes_an_address() {
    assert_eq!(address_for(Kind::Anthropic, None, None), Ok(None));
    assert_eq!(address_for(Kind::Openai, Some("  "), None), Ok(None));
    for native in [Kind::Gemini, Kind::Xai] {
        assert_eq!(
            address_for(native, Some("https://example.com"), None),
            Err(Refusal::NoAddress)
        );
    }
    assert_eq!(
        address_for(Kind::OpenaiCompatible, None, None),
        Err(Refusal::AddressNeeded)
    );
    assert!(
        address_for(
            Kind::OpenaiCompatible,
            Some("https://vllm.example.com"),
            None
        )
        .is_ok()
    );
}

#[test]
fn a_key_is_trimmed_and_bounded() {
    assert_eq!(key(" sk-123 "), Ok("sk-123".to_string()));
    assert_eq!(key("sk 123"), Err(Refusal::Key));
    assert_eq!(key(""), Err(Refusal::Key));
    assert_eq!(key(&"k".repeat(1001)), Err(Refusal::Key));
    assert!(key(&"k".repeat(1000)).is_ok());
}

#[test]
fn private_addresses_are_told_from_public_ones() {
    let ip = |text: &str| text.parse::<IpAddr>().expect("an address");
    for private in [
        "10.0.0.1",
        "172.16.0.1",
        "127.0.0.1",
        "169.254.1.1",
        "100.64.0.1",
        "::1",
        "fe80::1",
        "fc00::1",
        "::ffff:127.0.0.1",
        "::ffff:192.168.1.10",
    ] {
        assert!(private_ip(ip(private)), "{private}");
    }
    for public in [
        "8.8.8.8",
        "100.128.0.1",
        "100.63.255.255",
        "2001:4860::8888",
        "::ffff:8.8.8.8",
    ] {
        assert!(!private_ip(ip(public)), "{public}");
    }
}

#[test]
fn an_ipv4_address_written_as_ipv6_is_judged_as_ipv4() {
    let local = "http://[::ffff:127.0.0.1]:11434";
    let saved = address(local, Some("[::ffff:7f00:1]:11434")).expect("a confirmed local host");
    assert_eq!(saved.confirmed.as_deref(), Some("[::ffff:7f00:1]:11434"));
    assert_eq!(
        address("http://[::ffff:8.8.8.8]", None),
        Err(Refusal::PlainHttp)
    );
}

#[test]
fn a_fully_qualified_local_name_is_still_local() {
    for (sent, host) in [
        ("http://studio.local.:1234", "studio.local.:1234"),
        ("http://localhost.:11434", "localhost.:11434"),
    ] {
        let saved = address(sent, Some(host)).expect("a confirmed local host");
        assert_eq!(saved.confirmed.as_deref(), Some(host));
    }
}

#[test]
fn every_refusal_is_a_sentence_the_page_shows() {
    let refusals = [
        Refusal::Key,
        Refusal::KeyNeeded,
        Refusal::AddressNeeded,
        Refusal::NoAddress,
        Refusal::Address,
        Refusal::Parts,
        Refusal::PlainHttp,
        Refusal::ConfirmHost,
    ];
    let messages: std::collections::HashSet<_> =
        refusals.iter().map(|refusal| refusal.message()).collect();
    assert_eq!(messages.len(), refusals.len());
    assert!(messages.iter().all(|message| message.ends_with('.')));
}
