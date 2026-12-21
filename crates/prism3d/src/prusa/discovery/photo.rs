//! A camera request is a separate user action, never part of telemetry
//! polling. Reuse one verified MCP session from listing through image.

use serde_json::{Value, json};

use super::printers::Key;
use super::snapshot::{self, Snapshot};
use super::{Failure, Verified, bounded_result, post, unavailable};

// A 4 MiB JPEG grows by a third in base64. Only the image call needs this
// larger JSON/SSE budget; the catalogue and printer limits stay unchanged.
const MAX_REPLY: usize = 6 * 1024 * 1024;

impl Verified {
    pub(in crate::prusa) async fn photo<F: Future<Output = Result<(), Failure>>>(
        &self,
        key: &Key,
        hardware: Option<&[u8]>,
        active: impl Fn() -> F,
    ) -> Result<Snapshot, Failure> {
        let args = self
            .camera
            .as_ref()
            .and_then(|schema| arguments(schema, key))
            .ok_or_else(|| unavailable("snapshot tool unavailable"))?;
        let page = self
            .printers(std::slice::from_ref(key), |_| async {
                active().await?;
                Ok(true)
            })
            .await?;
        let printer = page
            .find(key)
            .filter(|p| p.tested)
            .ok_or_else(|| unavailable("unverified snapshot printer"))?;
        if hardware
            .is_some_and(|saved| Some(saved) != printer.hardware.as_ref().map(|h| h.as_slice()))
        {
            return Err(unavailable("snapshot printer changed"));
        }
        // One list and exactly one matched detail precede the photo.
        let id = self.list_id.ok_or(Failure::Unavailable)? + 2;
        let call = json!({
            "jsonrpc":"2.0", "method":"tools/call", "id":id,
            "params":{"name":"camera_snapshot","arguments":args}
        });
        active().await?;
        let response = post(&self.session, call)
            .await
            .map_err(|error| match error {
                Failure::Reconnect => Failure::Rejected,
                other => other,
            })?;
        let reply = bounded_result(response, id, MAX_REPLY).await?;
        let key = key.clone();
        tokio::task::spawn_blocking(move || snapshot::parse(&reply, &key))
            .await
            .ok()
            .flatten()
            .ok_or_else(|| unavailable("invalid snapshot"))
    }
}

fn arguments(schema: &Value, key: &Key) -> Option<Value> {
    let properties = &schema["properties"];
    if properties["printer_id"]["type"] != "string" || schema["required"] != json!(["printer_id"]) {
        return None;
    }
    let mut args = json!({"printer_id": key.id});
    if let Some(org) = &key.organization_id {
        let field = properties.get("organization_id")?;
        // Nullable MCP arguments can be described as anyOf [integer, null].
        let kind = field["type"].as_str().or_else(|| {
            field["anyOf"]
                .as_array()?
                .iter()
                .find_map(|s| s["type"].as_str().filter(|t| *t != "null"))
        })?;
        args["organization_id"] = match kind {
            "integer" => Value::from(org.parse::<u64>().ok().filter(|n| n.to_string() == *org)?),
            "string" => Value::from(org.clone()),
            _ => return None,
        };
    }
    Some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_send_an_exact_scoped_identifier_under_the_expected_contract() {
        let mut key = Key {
            id: "p".into(),
            organization_id: None,
        };
        let mut schema =
            json!({"properties":{"printer_id":{"type":"string"}},"required":["printer_id"]});
        assert_eq!(arguments(&schema, &key), Some(json!({"printer_id":"p"})));
        key.organization_id = Some("23".into());
        assert!(arguments(&schema, &key).is_none());
        schema["properties"]["organization_id"] =
            json!({"anyOf":[{"type":"null"},{"type":"integer"}]});
        assert_eq!(arguments(&schema, &key).unwrap()["organization_id"], 23);
        key.organization_id = Some("023".into());
        assert!(arguments(&schema, &key).is_none());
        schema["properties"]["organization_id"] = json!({"type":"string"});
        assert_eq!(arguments(&schema, &key).unwrap()["organization_id"], "023");
        schema["properties"]["organization_id"] = json!({"type":"boolean"});
        assert!(arguments(&schema, &key).is_none());
        schema["required"] = json!(["printer_id", "camera_id"]);
        assert!(arguments(&schema, &key).is_none());
    }
}
