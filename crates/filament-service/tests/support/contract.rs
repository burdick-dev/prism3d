//! Checks the public API's answers against its contract, `api/v1.yaml` (ADR 0021): each test that
//! calls an operation hands its answer here, so an answer the document does not describe fails the
//! test that got it.

use std::sync::OnceLock;

use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use yaml_rust2::Yaml;
use yaml_rust2::YamlLoader;

/// The contract as JSON, read once.
fn document() -> &'static Value {
    static DOCUMENT: OnceLock<Value> = OnceLock::new();
    DOCUMENT.get_or_init(|| {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/api/v1.yaml");
        let text = std::fs::read_to_string(path).expect("read api/v1.yaml");
        let yaml = YamlLoader::load_from_str(&text).expect("parse api/v1.yaml");
        json_of(&yaml[0])
    })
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

/// What `#/a/b` names in the document.
fn at(reference: &str) -> &'static Value {
    let pointer = reference.strip_prefix('#').expect("a local reference");
    document()
        .pointer(pointer)
        .unwrap_or_else(|| panic!("the contract has no {reference}"))
}

/// Fails unless the contract says `method` on `template` (such as `/catalog/filaments/{filament_id}`)
/// may answer `status` with `body` as `content_type`.
pub fn check(method: &str, template: &str, status: u16, content_type: &str, body: &Value) {
    let operation = &document()["paths"][template][method];
    assert!(
        operation.is_object(),
        "the contract has no {method} {template}"
    );
    let mut response = &operation["responses"][status.to_string()];
    if let Some(reference) = response["$ref"].as_str() {
        response = at(reference);
    }
    assert!(
        response.is_object(),
        "the contract does not let {method} {template} answer {status}"
    );
    let media = content_type.split(';').next().unwrap_or_default().trim();
    let schema = response["content"][media]["schema"].clone();
    assert!(
        schema.is_object(),
        "the contract does not let {method} {template} answer {status} as {media}"
    );
    let mut root = document().clone();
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
        "{method} {template} answered {status} outside the contract:\n{}\n{body:#}",
        wrong.join("\n")
    );
}

/// The value of the document's example `name`, under `components.examples`.
pub fn example(name: &str) -> Value {
    at(&format!("#/components/examples/{name}"))["value"].clone()
}
