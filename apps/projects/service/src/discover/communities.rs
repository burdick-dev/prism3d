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
        ("MyMiniFactory", "myminifactory.com"),
        ("Snapmaker Space", "space.snapmaker.com"),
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

pub fn normalize(entries: Vec<Entry>) -> Option<Vec<Entry>> {
    if entries.len() > MAX_COMMUNITIES {
        return None;
    }
    let mut used = HashSet::new();
    entries
        .into_iter()
        .map(|entry| {
            let entry = entry.normalized()?;
            used.insert(entry.domain.clone()).then_some(entry)
        })
        .collect()
}

impl Entry {
    pub fn normalized(self) -> Option<Self> {
        let name = self.name.trim();
        let domain = self.domain.trim().to_ascii_lowercase();
        (valid_name(name) && valid_domain(&domain)).then(|| Self {
            name: name.into(),
            domain,
        })
    }
}

pub fn add(custom: &mut Vec<Entry>, builtin: &[Entry], entry: Entry) -> bool {
    if custom.len() >= MAX_COMMUNITIES || known_domain(&entry.domain, builtin, custom) {
        return false;
    }
    custom.push(entry);
    true
}

fn valid_name(name: &str) -> bool {
    (1..=60).contains(&name.chars().count()) && !name.chars().any(char::is_control)
}

fn valid_domain(domain: &str) -> bool {
    domain.len() <= 253
        && domain
            .rsplit_once('.')
            .is_some_and(|(_, suffix)| valid_tld(suffix))
        && domain.split('.').all(valid_label)
}

fn valid_tld(suffix: &str) -> bool {
    suffix.len() >= 2
        && suffix.bytes().all(|c| c.is_ascii_lowercase())
        && !matches!(suffix, "localhost" | "local" | "internal" | "invalid")
}

fn valid_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

fn known_domain(domain: &str, builtin: &[Entry], custom: &[Entry]) -> bool {
    builtin
        .iter()
        .chain(custom)
        .any(|entry| entry.domain == domain)
}

pub fn valid_scope(domains: &[String], builtin: &[Entry], custom: &[Entry]) -> bool {
    !domains.is_empty()
        && domains.len() <= 2 * MAX_COMMUNITIES
        && domains.iter().collect::<HashSet<_>>().len() == domains.len()
        && domains
            .iter()
            .all(|domain| known_domain(domain, builtin, custom))
}

pub fn contains_host(domain: &str, host: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::Entry;
    use super::MAX_COMMUNITIES;
    use super::add;
    use super::defaults;
    use super::normalize;

    fn community(domain: impl Into<String>) -> Entry {
        Entry {
            name: " Model Club ".into(),
            domain: domain.into(),
        }
    }

    #[test]
    fn community_configuration_has_only_unique_web_hostnames() {
        let valid = normalize(vec![community(" Models.Print-Club.Example ")]).unwrap();
        assert_eq!(
            (&*valid[0].domain, &*valid[0].name),
            ("models.print-club.example", "Model Club")
        );
        for domain in [
            "https://printables.com",
            "printables.com/path",
            "printables.com:80",
            "127.0.0.1",
            "localhost",
            "makers.local",
            "-models.example",
            "models-.example",
            "a..example",
            "a._example",
            "a.e",
        ] {
            assert!(normalize(vec![community(domain)]).is_none(), "{domain}");
        }
        assert!(
            normalize(vec![
                community("models.example"),
                community("Models.Example")
            ])
            .is_none()
        );
    }

    #[test]
    fn custom_list_does_not_take_builtin_domains_or_exceed_its_limit() {
        let builtin = defaults();
        let mut custom = Vec::new();
        assert!(!add(&mut custom, &builtin, community("printables.com")));
        for i in 0..MAX_COMMUNITIES {
            assert!(add(
                &mut custom,
                &builtin,
                community(format!("models{i}.example"))
            ));
        }
        assert!(!add(&mut custom, &builtin, community("extra.example")));
        assert!(normalize(vec![community("a.example"); MAX_COMMUNITIES + 1]).is_none());
    }
}
