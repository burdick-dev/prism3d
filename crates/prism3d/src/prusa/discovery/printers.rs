//! Read-only discovery and per-printer checks. Detail arguments come only
//! from this session's listing, never directly from the browser.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Failure, Grant, PRINTERS_TOOL, post, result, tool_data, unavailable, unwrapped};
use crate::printers::reported_hardware as hardware;

mod telemetry;
pub(in crate::prusa) use telemetry::Telemetry;

pub(in crate::prusa) const MAX_PRINTERS: usize = 100;

#[derive(PartialEq, Serialize)]
pub(in crate::prusa) struct PrinterPage {
    pub printers: Vec<Printer>,
    pub truncated: bool,
    #[serde(skip)]
    pub complete: bool,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub(in crate::prusa) struct Key {
    pub id: String,
    pub organization_id: Option<String>,
}

impl Key {
    pub fn valid(&self) -> bool {
        valid_id(&self.id) && self.organization_id.as_deref().is_none_or(valid_id)
    }

    fn read(item: &Value) -> Option<Self> {
        let id = identifier(&item["id"])?;
        let organization_id = match &item["organization_id"] {
            Value::Null => None,
            value => Some(identifier(value)?),
        };
        Some(Self {
            id,
            organization_id,
        })
    }
}

fn valid_id(s: &str) -> bool {
    (1..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic())
}

/// Server-side evidence captured during review and rechecked on enrollment.
#[derive(PartialEq, Clone)]
pub(in crate::prusa) struct LocalMatch {
    pub id: Uuid,
    pub revision: Uuid,
    pub name: String,
}

// Never forward the provider payload: it can include a serial, job names,
// organization details or data unrelated to choosing a printer.
#[derive(PartialEq, Serialize)]
pub(in crate::prusa) struct Printer {
    #[serde(flatten)]
    pub key: Key,
    pub name: String,
    pub model: Option<String>,
    pub online: Option<bool>,
    pub state: Option<String>,
    #[serde(skip)]
    pub hardware: Option<[u8; 32]>,
    #[serde(skip)]
    pub local: Option<LocalMatch>,
    #[serde(skip)]
    pub telemetry: Option<Telemetry>,
    #[serde(skip)]
    pub tested: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub already_added: bool,
}

pub(in crate::prusa) type DetailTarget = (Key, Option<[u8; 32]>);

impl Grant {
    pub(in crate::prusa) async fn printers<F: Future<Output = Result<bool, Failure>>>(
        &mut self,
        expected: &[u8],
        selection: &[Key],
        active: impl Fn(Option<DetailTarget>) -> F,
    ) -> Result<PrinterPage, Failure> {
        let verified = self.verified_session().await?;
        if verified.subject != expected {
            return Err(Failure::Reconnect);
        }
        let id = verified
            .list_id
            .ok_or_else(|| unavailable("printer list not advertised"))?;
        let request = json!({
            "jsonrpc":"2.0", "method":"tools/call", "id":id,
            "params":{"name":PRINTERS_TOOL, "arguments":{}}
        });
        // auth_me succeeded. A tool-specific refusal does not establish
        // that the account itself was revoked.
        active(None).await?;
        let response = post(&verified.session, request)
            .await
            .map_err(|error| match error {
                Failure::Reconnect => Failure::Rejected,
                other => other,
            })?;
        let reply = result(response, id).await?;
        let mut page =
            tool_data(&reply, page).ok_or_else(|| unavailable("invalid printer list"))?;
        if !selection.is_empty() {
            let schema = verified
                .detail
                .ok_or_else(|| unavailable("printer_get not advertised"))?;
            let checks = page.check(&verified.session, id, &schema, selection, active);
            tokio::time::timeout(std::time::Duration::from_secs(45), checks)
                .await
                .map_err(|_| Failure::Unavailable)??;
        }
        Ok(page)
    }
}

impl PrinterPage {
    pub fn find(&self, key: &Key) -> Option<&Printer> {
        self.printers.iter().find(|p| &p.key == key)
    }

    async fn check<F: Future<Output = Result<bool, Failure>>>(
        &mut self,
        session: &reqwest::RequestBuilder,
        mut id: usize,
        schema: &Value,
        selection: &[Key],
        active: impl Fn(Option<DetailTarget>) -> F,
    ) -> Result<(), Failure> {
        for key in selection {
            let Some(printer) = self.printers.iter_mut().find(|p| &p.key == key) else {
                continue;
            };
            let Some(arguments) = arguments(schema, key) else {
                continue;
            };
            id += 1;
            let call = json!({
                "jsonrpc":"2.0", "method":"tools/call", "id":id,
                "params":{"name":"printer_get", "arguments":arguments}
            });
            if !active(Some((key.clone(), printer.hardware))).await? {
                continue;
            }
            let response = match post(session, call).await {
                Ok(response) => response,
                Err(error @ Failure::Limited(_)) => return Err(error),
                Err(Failure::Reconnect | Failure::Rejected) => return Err(Failure::Rejected),
                Err(_) => continue,
            };
            if let Ok(reply) = result(response, id).await {
                printer.verify(&reply);
            }
        }
        Ok(())
    }
}

fn arguments(schema: &Value, key: &Key) -> Option<Value> {
    let fields = schema["properties"].as_object()?;
    let name = match (fields.contains_key("printer_id"), fields.contains_key("id")) {
        (true, false) => "printer_id",
        (false, true) => "id",
        _ => return None,
    };
    let typed = |name: &str, value: &str| match fields[name]["type"].as_str() {
        Some("integer") => value
            .parse::<u64>()
            .ok()
            .filter(|n| n.to_string() == value)
            .map(Value::from),
        _ => Some(Value::from(value)),
    };
    let mut args = json!({(name):typed(name, &key.id)?});
    if let Some(org) = &key.organization_id
        && fields.contains_key("organization_id")
    {
        args["organization_id"] = typed("organization_id", org)?;
    }
    Some(args)
}

impl Printer {
    fn verify(&mut self, reply: &Value) {
        let detail = tool_data(reply, |v| {
            let data = unwrapped(v)?;
            if Key::read(data)? != self.key {
                return None;
            }
            let online = data["online"].as_bool()?;
            let state = label(&data["state"]);
            let telemetry = Telemetry::read(data, online, state.as_deref());
            Some((online, state, hardware(data), telemetry))
        });
        let Some((online, state, serial, telemetry)) = detail else {
            return;
        };
        if self.hardware.is_some() && self.hardware != serial {
            return;
        }
        self.hardware = serial;
        self.online = Some(online);
        self.state = state;
        self.telemetry = telemetry;
        self.tested = true;
    }
}

fn page(value: &Value) -> Option<PrinterPage> {
    let data = unwrapped(value)?;
    let items = data.get("items")?.as_array()?;
    let mut printers = Vec::new();
    let mut seen = HashSet::new();
    for item in items.iter().take(MAX_PRINTERS) {
        let key = Key::read(item)?;
        if !seen.insert(key.clone()) {
            continue;
        }
        printers.push(Printer {
            key,
            name: label(&item["name"])?,
            model: label(&item["model"]).or_else(|| label(&item["model"]["name"])),
            online: item["online"].as_bool(),
            state: label(&item["state"]),
            hardware: hardware(item),
            local: None,
            telemetry: None,
            tested: false,
            already_added: false,
        });
    }
    // A partial page cannot revoke a saved binding. Treat ambiguous
    // pagination metadata conservatively rather than inferring absence.
    let truncated = items.len() > MAX_PRINTERS
        || data
            .get("total")
            .is_some_and(|total| total.as_u64() != Some(items.len() as u64))
        || ["has_more", "next", "nextCursor", "next_cursor"]
            .iter()
            .any(|field| data.get(field).is_some_and(|v| !v.is_null() && v != false));
    Some(PrinterPage {
        complete: !truncated
            && (data["total"].as_u64() == Some(items.len() as u64) || data["has_more"] == false),
        printers,
        truncated,
    })
}

fn identifier(value: &Value) -> Option<String> {
    match value {
        Value::Number(n) if n.is_u64() => Some(n.to_string()),
        Value::String(s) if valid_id(s) => Some(s.clone()),
        _ => None,
    }
}

fn label(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control))
        .then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_send_advertised_identifiers_and_never_coerce_distinct_ids() {
        let schema = json!({"properties":{"id":{"type":"integer"}}});
        let mut key = Key {
            id: "23".into(),
            organization_id: None,
        };
        assert_eq!(arguments(&schema, &key), Some(json!({"id":23})));
        key.id = "023".into();
        assert!(arguments(&schema, &key).is_none());
        for properties in [json!({}), json!({"id":{},"printer_id":{}})] {
            assert!(arguments(&json!({"properties":properties}), &key).is_none());
        }
    }

    #[test]
    fn a_detail_cannot_substitute_another_machine_from_the_same_organization() {
        let data = json!({"items":[{"id":1,"name":"A","serial":"CZPX0422X003XC01234"}]});
        let mut list = page(&data).unwrap();
        let printer = &mut list.printers[0];
        for result in [
            json!({"id":2,"online":true}),
            json!({"id":1,"serial":"CZPX0422X003XC01235","online":true}),
            json!({"id":1,"online":true}),
        ] {
            printer.verify(&json!({"structuredContent":result}));
            assert!(!printer.tested);
        }
    }

    #[test]
    fn only_the_detail_state_indicates_an_active_job_and_no_job_id_is_needed() {
        let data = json!({"items":[
            {"id":1,"name":"Desk","state":"PRINTING","firmware":"from-list"}
        ]});
        let mut list = page(&data).unwrap();
        let printer = &mut list.printers[0];
        let mut detail = json!({
            "id":1,"online":true,"progress_percent":0,"time_remaining_seconds":123,
            "estimated_end":"2030-02-03 04:05:06Z"
        });
        printer.verify(&json!({"structuredContent":detail}));
        assert!(printer.tested);
        assert!(printer.telemetry.is_none());

        detail["state"] = json!("printing");
        printer.verify(&json!({"structuredContent":detail}));
        let telemetry = json!(printer.telemetry);
        assert_eq!(telemetry["progress_percent"], 0.0);
        assert_eq!(telemetry["time_remaining_seconds"], 123);
        assert!(telemetry["estimated_end"].is_null());
        assert!(json!(printer).get("telemetry").is_none());
    }

    #[test]
    fn duplicate_ids_are_scoped_to_the_organization_not_the_name() {
        let item = json!({"id":"1","name":"Desk","model":{"name":"XL"}});
        let second = json!({"id":"1","name":"Desk","organization_id":"other"});
        let data = json!({"result":{"items":[item,item,second]}});
        let list = page(&data).unwrap();
        assert_eq!(list.printers.len(), 2);
        assert_eq!(list.printers[0].model.as_deref(), Some("XL"));
        assert_eq!(
            list.printers[1].key.organization_id.as_deref(),
            Some("other")
        );
        assert!(!list.truncated);
    }

    #[test]
    fn discovery_is_bounded_and_refuses_unusable_printer_identities() {
        let items: Vec<_> = (0..=MAX_PRINTERS)
            .map(|id| json!({"id":id,"name":"Desk"}))
            .collect();
        let list = page(&json!({"items":items})).unwrap();
        assert!(list.truncated);
        assert_eq!(list.printers.len(), MAX_PRINTERS);
        for extra in [
            json!({"items":[],"nextCursor":"more"}),
            json!({"items":[],"has_more":true}),
            json!({"items":[],"total":"unknown"}),
        ] {
            assert!(page(&extra).unwrap().truncated);
        }
        for item in [
            json!({"id":"one","name":"Desk","organization_id":false}),
            json!({"id":true,"name":"Desk"}),
            json!({"id":"two","name":"   "}),
        ] {
            assert!(page(&json!({"items":[item]})).is_none());
        }
    }
}
