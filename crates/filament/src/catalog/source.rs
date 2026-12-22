//! The sources the catalog's values come from, and which of them each value came from (ADR 0016).
//! The catalog names them by id; its `sources` table holds each one's credit.

use std::collections::BTreeMap;

use serde::Serialize;

/// A source that values are taken from. When more than one has a value, the one listed first
/// here wins (ADR 0016).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Source {
    /// The maker's own technical data sheet. A maker's sheet is more authoritative than any open
    /// database, so it wins every value it has.
    #[serde(rename = "maker")]
    MakerDataSheet,
    #[serde(rename = "ofdb")]
    OpenFilamentDatabase,
    #[serde(rename = "openprinttag")]
    OpenPrintTag,
}

impl Source {
    /// Every source, in the order they win.
    pub const ALL: [Self; 3] = [
        Self::MakerDataSheet,
        Self::OpenFilamentDatabase,
        Self::OpenPrintTag,
    ];

    /// The id the catalog names this source by.
    pub fn id(self) -> &'static str {
        match self {
            Self::MakerDataSheet => "maker",
            Self::OpenFilamentDatabase => "ofdb",
            Self::OpenPrintTag => "openprinttag",
        }
    }

    /// The source the catalog names `id`, or `None` for one Prism3D does not know.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.id() == id)
    }
}

/// Which source each value came from, by the value's field name. A value no source has is not
/// listed.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Sources(BTreeMap<String, Source>);

impl Sources {
    pub fn get(&self, field: &str) -> Option<Source> {
        self.0.get(field).copied()
    }

    /// Each field and the id of the source it came from, as a spool's copy keeps them.
    pub fn ids(&self) -> BTreeMap<String, String> {
        self.0
            .iter()
            .map(|(field, source)| (field.clone(), source.id().to_string()))
            .collect()
    }

    /// The sources named, each once.
    pub fn used(&self) -> impl Iterator<Item = Source> + '_ {
        self.0.values().copied()
    }

    /// Reads a `sources` column: a JSON object of field names to source ids. Null is no sources.
    pub(super) fn parse(json: Option<&str>) -> Result<Self, String> {
        let Some(json) = json else {
            return Ok(Self::default());
        };
        let named: BTreeMap<String, String> =
            serde_json::from_str(json).map_err(|error| format!("sources: {error}"))?;
        named
            .into_iter()
            .map(|(field, id)| match Source::from_id(&id) {
                Some(source) => Ok((field, source)),
                None => Err(format!("sources: unknown source {id:?}")),
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    /// Records where a value came from, for values Prism3D sums up itself, such as a filament's
    /// sizes across its colors.
    pub(super) fn set(&mut self, field: &str, source: Source) {
        self.0.insert(field.to_string(), source);
    }
}

#[cfg(test)]
mod tests {
    use super::Sources;

    #[test]
    fn an_unknown_source_refuses_the_whole_map_instead_of_giving_partial_credit() {
        let map = r#"{"bed":"ofdb","nozzle":"unlisted"}"#;
        assert_eq!(
            Sources::parse(Some(map)).unwrap_err(),
            "sources: unknown source \"unlisted\""
        );
    }
}
