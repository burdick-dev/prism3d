mod handoff;
mod preview;

use super::Failure;
use super::Provider;
use super::parse;
use super::scoped_results;

#[test]
fn only_selected_hosts_and_web_links_survive_either_response() {
    let hits = r#"[
        {"title":"Clip","url":"https://www.printables.com/model/1","description":"Model excerpt"},
        {"title":"Repeat","url":"https://www.printables.com/model/1#other"},
        {"title":"Wrong domain","url":"https://printables.com.example/model/2"},
        {"title":"Non-web","url":"ftp://printables.com/model/3"},
        {"title":"Other model site","url":"https://makerworld.com/en/models/4"},
        {"title":"Lid","url":"https://printables.com/model/5"},
        {"title":"Unexpected port","url":"https://printables.com:5000/model/6"},
        {"title":"No credentials in results","url":"https://user:secret@printables.com/model/6"}
    ]"#;
    for (provider, payload) in [
        (
            Provider::Brave,
            format!(r#"{{"web":{{"results":{hits}}}}}"#),
        ),
        (
            Provider::Mojeek,
            format!(r#"{{"response":{{"status":"OK","results":{hits}}}}}"#),
        ),
    ] {
        let results = scoped_results(
            provider,
            parse(provider, payload.as_bytes()).unwrap(),
            &["printables.com".into()],
        );
        let titles: Vec<_> = results.iter().map(|result| result.title.as_str()).collect();
        assert_eq!(titles, ["Clip", "Lid"]);
        assert_eq!(results[0].snippet.as_deref(), Some("Model excerpt"));
        assert_eq!(results[1].snippet, None);
    }
}

#[test]
fn mojeek_response_status_can_report_failure_even_with_http_success() {
    for (payload, expected) in [
        (
            r#"{"response":{"status":"ERROR: Daily Limit Reached"}}"#,
            Failure::Limit,
        ),
        (
            r#"{"response":{"status":"Access Denied: invalid key/password","results":[]}}"#,
            Failure::KeyRejected,
        ),
        (
            r#"{"response":{"status":"ERROR: service unavailable"}}"#,
            Failure::UnexpectedReply,
        ),
        (r#"{"response":{"results":[]}}"#, Failure::UnexpectedReply),
    ] {
        let failure = parse(Provider::Mojeek, payload.as_bytes()).err().unwrap();
        assert_eq!(
            std::mem::discriminant(&failure),
            std::mem::discriminant(&expected)
        );
    }
}
