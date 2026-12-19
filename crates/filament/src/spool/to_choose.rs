//! Spools whose filament is still to be chosen (ADR 0026), and which of a color, custom values or
//! a filament to be chosen a new spool is.

use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::Custom;
use super::Of;
use super::Refusal;
use super::filled;

/// The most catalog colors a spool to be chosen keeps as its likely matches.
pub const MOST_CANDIDATES: usize = 20;

/// A spool whose filament is still to be chosen: the name the seller gave it, such as `Ocean
/// Blue`, and the catalog colors it likely is, for the person to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToChoose {
    pub name: String,
    #[serde(default)]
    pub candidates: Vec<Uuid>,
}

impl ToChoose {
    /// Its name trimmed, or `None` when it has none or too many candidates.
    fn checked(self) -> Option<Self> {
        let name = filled(Some(self.name))?;
        (self.candidates.len() <= MOST_CANDIDATES).then_some(Self {
            name,
            candidates: self.candidates,
        })
    }
}

/// What the spools are, from the one of a color, custom values or a filament to be chosen the
/// form sends. Only spools of a color are added like another.
pub(super) fn of(
    color: Option<Uuid>,
    custom: Option<Custom>,
    to_choose: Option<ToChoose>,
    like: bool,
) -> Result<Of, Refusal> {
    match (color, custom, to_choose) {
        (Some(color), None, None) => Ok(Of::Color(color)),
        (None, Some(custom), None) if !like => Ok(Of::Custom(custom)),
        (None, None, Some(to_choose)) if !like => to_choose
            .checked()
            .map(Of::ToChoose)
            .ok_or(Refusal::ToChoose),
        _ => Err(Refusal::Of),
    }
}
