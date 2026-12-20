use std::collections::{BTreeSet, HashSet};

use reqwest::RequestBuilder;
use serde::Deserialize;
use serde_json::Value;

use super::{Failure, Provider, WebSearch, read_response};

pub(in crate::discover) struct Catalog(BTreeSet<String>);

/// The nonempty set of exact engine names checked against a fresh catalog.
pub(in crate::discover) struct EngineSelection<'a>(&'a [String]);

impl EngineSelection<'_> {
    pub(super) fn reported_failures(&self, reports: &[Value]) -> Vec<String> {
        let reported: HashSet<_> = reports
            .iter()
            .filter_map(|report| match report.as_array()?.as_slice() {
                [Value::String(name), Value::String(_)] => Some(name.as_str()),
                _ => None,
            })
            .collect();
        self.0
            .iter()
            .filter(|name| reported.contains(name.as_str()))
            .cloned()
            .collect()
    }
}

#[derive(Deserialize)]
struct Config {
    engines: Vec<Engine>,
}

#[derive(Deserialize)]
struct Engine {
    name: String,
    categories: Vec<String>,
    enabled: bool,
}

impl Catalog {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let config: Config = serde_json::from_slice(bytes).ok()?;
        let mut names = HashSet::new();
        let mut selectable = BTreeSet::new();
        for engine in &config.engines {
            // If an explicit engine can't be resolved, SearXNG may use its
            // default category. No loaded engine may participate by default.
            if engine.enabled
                || !valid_name(&engine.name)
                || !names.insert(engine.name.as_str())
                || engine.categories.is_empty()
            {
                return None;
            }
            if engine.is_general_web() {
                selectable.insert(engine.name.clone());
            }
        }
        Some(Self(selectable))
    }

    pub(in crate::discover) fn names(self) -> Vec<String> {
        self.0.into_iter().collect()
    }

    pub(in crate::discover) fn select<'a>(
        &self,
        names: &'a [String],
    ) -> Option<EngineSelection<'a>> {
        let mut seen = HashSet::new();
        (!names.is_empty()
            && names
                .iter()
                .all(|name| self.0.contains(name) && seen.insert(name)))
        .then_some(EngineSelection(names))
    }
}

impl Engine {
    fn is_general_web(&self) -> bool {
        let has = |category| self.categories.iter().any(|name| name == category);
        // Some plain web engines (such as Mwmbl) only declare "general".
        has("general") && (self.categories.len() == 1 || has("web"))
    }
}

fn valid_name(name: &str) -> bool {
    // The upstream parser splits on commas and trims whitespace.
    !name.is_empty()
        && name.trim() == name
        && !name.contains(',')
        && !name.chars().any(char::is_control)
}

impl WebSearch {
    pub(in crate::discover) async fn searxng_catalog(&self) -> Option<Catalog> {
        let response = self
            .local
            .as_ref()?
            .get(&self.searxng_config)
            .send()
            .await
            .ok()?;
        let bytes = read_response(Provider::Searxng, response).await.ok()?;
        Catalog::parse(&bytes)
    }

    pub(super) fn searxng_request(
        &self,
        engines: &EngineSelection<'_>,
        query: &str,
        page: u8,
    ) -> Result<RequestBuilder, Failure> {
        Ok(self
            .local
            .as_ref()
            .ok_or(Failure::Unavailable)?
            .post(&self.searxng)
            .form(&[
                ("q", query),
                ("format", "json"),
                ("engines", &engines.0.join(",")),
                ("safesearch", "2"),
                ("pageno", &page.to_string()),
            ]))
    }
}

#[cfg(test)]
pub(in crate::discover) fn fixture_config() -> serde_json::Value {
    serde_json::json!({"engines":[
        {"name":"mwmbl", "categories":["general"], "enabled":false},
        {"name":"duckduckgo", "categories":["general","web"], "enabled":false},
        {"name":"image search", "categories":["images","web"], "enabled":false},
        {"name":"encyclopedia", "categories":["general","wikimedia"], "enabled":false}
    ]})
}

#[cfg(test)]
pub(super) fn fixture_selection(names: &[String]) -> EngineSelection<'_> {
    Catalog::parse(&serde_json::to_vec(&fixture_config()).unwrap())
        .unwrap()
        .select(names)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ambiguous_or_malformed_catalog_entries_cannot_supply_an_engine_selection() {
        for name in [
            "",
            " leading",
            "trailing ",
            "two,names",
            "control\ncharacter",
            "mwmbl",
        ] {
            let mut config = fixture_config();
            config["engines"][1]["name"] = json!(name);
            assert!(Catalog::parse(&serde_json::to_vec(&config).unwrap()).is_none());
        }
        let mut config = fixture_config();
        config["engines"][1]["categories"] = json!([]);
        assert!(Catalog::parse(&serde_json::to_vec(&config).unwrap()).is_none());
    }

    #[test]
    fn a_safe_catalog_can_have_no_selectable_engines() {
        let config = Catalog::parse(br#"{"engines":[]}"#).unwrap();
        assert!(config.select(&[]).is_none());
        assert!(config.names().is_empty());
    }
}
