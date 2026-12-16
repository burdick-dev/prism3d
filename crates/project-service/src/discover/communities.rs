//! The configurable scope for web search, not a list of sites the server may fetch.

use std::collections::HashSet;

use serde::Deserialize;
use serde::Serialize;

pub const MAX_COMMUNITIES: usize = 10;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    pub domain: String,
}

#[derive(Serialize)]
pub struct Community {
    #[serde(flatten)]
    entry: Entry,
    custom: bool,
}

pub fn defaults() -> Vec<Entry> {
    [
        ("MakerWorld", "makerworld.com"),
        ("Printables", "printables.com"),
        ("Thingiverse", "thingiverse.com"),
    ]
    .into_iter()
    .map(|(name, domain)| Entry {
        name: name.into(),
        domain: domain.into(),
    })
    .collect()
}

pub fn list(builtin: &[Entry], custom: Vec<Entry>) -> Vec<Community> {
    builtin
        .iter()
        .cloned()
        .chain(
            custom
                .into_iter()
                .filter(|entry| !builtin.iter().any(|default| default.domain == entry.domain)),
        )
        .enumerate()
        .map(|(i, entry)| Community {
            entry,
            custom: i >= builtin.len(),
        })
        .collect()
}

pub fn normalize(entries: Vec<Entry>, builtin: &[Entry]) -> Option<Vec<Entry>> {
    if entries.len() > MAX_COMMUNITIES {
        return None;
    }
    let mut used: HashSet<String> = builtin.iter().map(|e| e.domain.clone()).collect();
    entries
        .into_iter()
        .map(|entry| {
            let name = entry.name.trim();
            let domain = entry.domain.trim().to_ascii_lowercase();
            if name.is_empty()
                || name.chars().count() > 60
                || name.chars().any(char::is_control)
                || !valid_domain(&domain)
                || !used.insert(domain.clone())
            {
                return None;
            }
            Some(Entry {
                name: name.into(),
                domain,
            })
        })
        .collect()
}

fn valid_domain(domain: &str) -> bool {
    let Some((_, suffix)) = domain.rsplit_once('.') else {
        return false;
    };
    domain.len() <= 253
        && suffix.len() >= 2
        && suffix.bytes().all(|c| c.is_ascii_lowercase())
        && !matches!(suffix, "localhost" | "local" | "internal" | "invalid")
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

pub fn valid_scope(domains: &[String], builtin: &[Entry], custom: &[Entry]) -> bool {
    !domains.is_empty()
        && domains.len() <= 2 * MAX_COMMUNITIES
        && domains.iter().collect::<HashSet<_>>().len() == domains.len()
        && domains.iter().all(|domain| {
            builtin
                .iter()
                .chain(custom)
                .any(|entry| entry.domain == *domain)
        })
}

pub fn contains_host(domain: &str, host: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}
