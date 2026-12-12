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
    #[serde(rename = "filamentcolors")]
    FilamentColors,
}

impl Source {
    /// Every source, in the order they win.
    pub const ALL: [Self; 4] = [
        Self::MakerDataSheet,
        Self::OpenFilamentDatabase,
        Self::OpenPrintTag,
        Self::FilamentColors,
    ];

    /// The id the catalog names this source by.
    pub fn id(self) -> &'static str {
        match self {
            Self::MakerDataSheet => "maker",
            Self::OpenFilamentDatabase => "ofdb",
            Self::OpenPrintTag => "openprinttag",
            Self::FilamentColors => "filamentcolors",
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

    /// Reads a `sources` column: a JSON object of field names to source ids. A source Prism3D does
    /// not know is left out; the catalog is checked for those when it is opened.
    pub(super) fn parse(json: Option<&str>) -> Self {
        let named: BTreeMap<String, String> = json
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default();
        Self(
            named
                .into_iter()
                .filter_map(|(field, id)| Some((field, Source::from_id(&id)?)))
                .collect(),
        )
    }

    /// Records where a value came from, for values Prism3D sums up itself, such as a filament's
    /// sizes across its colors.
    pub(super) fn set(&mut self, field: &str, source: Source) {
        self.0.insert(field.to_string(), source);
    }
}
