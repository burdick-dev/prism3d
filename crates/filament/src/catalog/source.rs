//! The catalogs the merged catalog is built from, and which of them each value came from.

use std::collections::BTreeMap;

use serde::Serialize;

/// A catalog that values are taken from. When more than one has a value, the one listed first
/// here wins (ADR 0016, Amendment 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Source {
    /// The maker's own technical data sheet, as burdick-dev/prism3d-filament-catalog publishes it. A
    /// maker's sheet is more authoritative than any open database, so it wins every value it has.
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

    /// The credit for this source: who keeps it, its license, and where to find it. The
    /// Open Filament Database asks for a link, and FilamentColors.xyz's license requires one.
    pub fn credit(self) -> &'static str {
        match self {
            Self::MakerDataSheet => {
                "makers' own technical data sheets, each linked from its filament (gathered by \
                 burdick-dev, MIT, https://github.com/burdick-dev/prism3d-filament-catalog)"
            }
            Self::OpenFilamentDatabase => {
                "the Open Filament Database (SimplyPrint, MIT, https://openfilamentdatabase.org)"
            }
            Self::OpenPrintTag => "OpenPrintTag (Prusa Research, MIT, https://openprinttag.org)",
            Self::FilamentColors => "FilamentColors.xyz (CC BY 4.0, https://filamentcolors.xyz)",
        }
    }
}

/// Which source each value came from, by the value's field name. A value no source has is not
/// listed.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Sources(BTreeMap<&'static str, Source>);

impl Sources {
    pub fn get(&self, field: &str) -> Option<Source> {
        self.0.get(field).copied()
    }

    pub(super) fn set(&mut self, field: &'static str, source: Source) {
        self.0.insert(field, source);
    }

    /// Takes `offered` into `value` when `value` has nothing yet, and records where it came from.
    pub(super) fn fill<T>(
        &mut self,
        field: &'static str,
        value: &mut Option<T>,
        offered: Option<T>,
        source: Source,
    ) {
        if value.is_none()
            && let Some(offered) = offered
        {
            *value = Some(offered);
            self.set(field, source);
        }
    }

    /// Takes `offered` into `value` whatever `value` holds, and records where it came from. For the
    /// catalog that wins every value it has: a maker's own data sheet.
    pub(super) fn claim<T>(
        &mut self,
        field: &'static str,
        value: &mut Option<T>,
        offered: Option<T>,
        source: Source,
    ) {
        if let Some(offered) = offered {
            *value = Some(offered);
            self.set(field, source);
        }
    }

    /// Takes `offered` into `value` when `value` has nothing yet or came from a catalog that wins
    /// less often, and records where it came from. For values gathered in no particular source
    /// order, such as a filament's sizes across its colors.
    pub(super) fn prefer<T>(
        &mut self,
        field: &'static str,
        value: &mut Option<T>,
        offered: Option<T>,
        source: Source,
    ) {
        let better = match self.get(field) {
            Some(known) => value.is_none() || source < known,
            None => value.is_none(),
        };
        if better && let Some(offered) = offered {
            *value = Some(offered);
            self.set(field, source);
        }
    }

    /// Takes `offered` into an empty list, and records where it came from.
    pub(super) fn fill_list<T>(
        &mut self,
        field: &'static str,
        value: &mut Vec<T>,
        offered: Vec<T>,
        source: Source,
    ) {
        if value.is_empty() && !offered.is_empty() {
            *value = offered;
            self.set(field, source);
        }
    }
}
