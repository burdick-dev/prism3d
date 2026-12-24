//! Checks the public API's answers against its contract, `api/v1.yaml` (ADR 0021): each test that
//! calls an operation hands its answer here, so an answer the document does not describe fails the
//! test that got it.

use std::sync::OnceLock;

use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use yaml_rust2::Yaml;
use yaml_rust2::YamlLoader;

/// The public API's contract as JSON, read once.
fn document() -> &'static Value {
    static DOCUMENT: OnceLock<Value> = OnceLock::new();
    DOCUMENT.get_or_init(|| read("api/v1.yaml"))
}

/// The Spoolman-compatible API's contract as JSON, read once (ADR 0014).
pub fn spoolman() -> &'static Value {
    static DOCUMENT: OnceLock<Value> = OnceLock::new();
    DOCUMENT.get_or_init(|| read("api/spoolman/spoolman.yaml"))
}

/// A YAML file of this crate, such as a contract, as JSON.
pub fn read(path: &str) -> Value {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("read {path}"));
    let yaml = YamlLoader::load_from_str(&text).unwrap_or_else(|_| panic!("parse {path}"));
    json_of(&yaml[0])
}

fn json_of(yaml: &Yaml) -> Value {
    match yaml {
        Yaml::Real(text) => json!(text.parse::<f64>().expect("number")),
        Yaml::Integer(number) => json!(number),
        Yaml::String(text) => json!(text),
        Yaml::Boolean(flag) => json!(flag),
        Yaml::Array(items) => Value::Array(items.iter().map(json_of).collect()),
        Yaml::Hash(entries) => {
            let mut object = Map::new();
            for (key, value) in entries {
                let key = match key {
                    Yaml::String(text) => text.clone(),
                    Yaml::Integer(number) => number.to_string(),
                    other => panic!("a key the contract checker does not read: {other:?}"),
                };
                object.insert(key, json_of(value));
            }
            Value::Object(object)
        }
        Yaml::Null => Value::Null,
        other => panic!("YAML the contract checker does not read: {other:?}"),
    }
}

/// What `#/a/b` names in `document`.
fn at(document: &'static Value, reference: &str) -> &'static Value {
    let pointer = reference.strip_prefix('#').expect("a local reference");
    document
        .pointer(pointer)
        .unwrap_or_else(|| panic!("the contract has no {reference}"))
}

/// Fails unless the contract says `method` on `template` (such as `/catalog/filaments/{filament_id}`)
/// may answer `status` with `body` as `content_type`.
pub fn check(method: &str, template: &str, status: u16, content_type: &str, body: &Value) {
    checked(document(), method, template, status, content_type, body);
}

/// As [`check`], for the Spoolman-compatible API's contract.
pub fn check_spoolman(method: &str, template: &str, status: u16, content_type: &str, body: &Value) {
    checked(spoolman(), method, template, status, content_type, body);
}

/// Spoolman's `299` describes a JSON websocket message, not an HTTP status.
pub fn check_spoolman_event(template: &str, body: &Value) {
    check_spoolman("get", template, 299, "application/json", body);
}

fn checked(
    document: &'static Value,
    method: &str,
    template: &str,
    status: u16,
    content_type: &str,
    body: &Value,
) {
    let operation = &document["paths"][template][method];
    assert!(
        operation.is_object(),
        "the contract has no {method} {template}"
    );
    let mut response = &operation["responses"][status.to_string()];
    if let Some(reference) = response["$ref"].as_str() {
        response = at(document, reference);
    }
    assert!(
        response.is_object(),
        "the contract does not let {method} {template} answer {status}"
    );
    if status == 204 {
        assert!(
            response.get("content").is_none(),
            "the contract gives {method} {template}'s {status} a body"
        );
        return;
    }
    let media = content_type.split(';').next().unwrap_or_default().trim();
    let schema = response["content"][media]["schema"].clone();
    assert!(
        schema.is_object(),
        "the contract does not let {method} {template} answer {status} as {media}"
    );
    let what = format!("{method} {template} answered {status}");
    valid(document, schema, body, &what);
}

/// Checks a request the tests send to `method` at `template` against its `requestBody`, so a test
/// that sends what the contract does not describe fails, rather than passing on a lenient service.
/// A request a test sends on purpose to be refused is sent without this check.
pub fn check_request(method: &str, template: &str, body: &Value) {
    checked_request(
        document(),
        method,
        template,
        &["application/json", "application/merge-patch+json"],
        body,
    );
}

/// Checks a JSON request body against the Spoolman-compatible API's contract.
pub fn check_spoolman_request(method: &str, template: &str, body: &Value) {
    checked_request(spoolman(), method, template, &["application/json"], body);
}

fn checked_request(
    document: &'static Value,
    method: &str,
    template: &str,
    media: &[&str],
    body: &Value,
) {
    let operation = &document["paths"][template][method];
    let content = &operation["requestBody"]["content"];
    let schema = media
        .iter()
        .map(|media| content[media]["schema"].clone())
        .find(Value::is_object)
        .unwrap_or_default();
    assert!(
        schema.is_object(),
        "the contract takes no JSON body at {method} {template}"
    );
    valid(
        document,
        schema,
        body,
        &format!("{method} {template} was sent"),
    );
}

fn valid(document: &Value, schema: Value, body: &Value, what: &str) {
    let mut root = document.clone();
    root["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
    root["$defs"] = json!({ "answer": schema });
    root["$ref"] = json!("#/$defs/answer");
    let validator = jsonschema::draft202012::new(&root).expect("the contract's schemas compile");
    let wrong: Vec<String> = validator
        .iter_errors(body)
        .map(|error| format!("{} at {}", error, error.instance_path()))
        .collect();
    assert!(
        wrong.is_empty(),
        "{what} outside the contract:\n{}\n{body:#}",
        wrong.join("\n")
    );
}

/// The value of the document's example `name`, under `components.examples`.
pub fn example(name: &str) -> Value {
    at(document(), &format!("#/components/examples/{name}"))["value"].clone()
}
