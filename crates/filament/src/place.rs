//! Places (#123 step 5.4): where a spool is kept. You add shelves (and the racks and boxes that
//! work like them) and dryers; printers come from the workshop. A box sits inside a shelf, one
//! level deep. Capacity is shown, not enforced.

use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

/// The places you add. Printers are not among them: each workshop printer is a place already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    /// A shelf, rack, cabinet or box: somewhere spools are stored.
    Shelf,
    Dryer,
}

impl PlaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shelf => "shelf",
            Self::Dryer => "dryer",
        }
    }
}

/// The Add a place and Edit place forms as they are sent. An edit leaves the kind as it was.
#[derive(Debug, Clone, Deserialize)]
pub struct PlaceForm {
    pub name: String,
    pub kind: Option<PlaceKind>,
    /// The shelf it sits inside, for a box.
    pub parent_id: Option<Uuid>,
    pub capacity: Option<i32>,
}

/// A place form that keeps the rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedPlace {
    pub name: String,
    pub kind: PlaceKind,
    pub parent_id: Option<Uuid>,
    pub capacity: Option<i32>,
}

/// The longest name a place card shows without breaking its layout.
pub const LONGEST_NAME: usize = 60;

impl PlaceForm {
    /// Checks the form; `kind` is the place's kind when it is being edited.
    pub fn check(self, kind: Option<PlaceKind>) -> Result<CheckedPlace, String> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err("Give the place a name.".to_string());
        }
        if name.chars().count() > LONGEST_NAME {
            return Err(format!("Keep the name to {LONGEST_NAME} characters."));
        }
        let kind = kind.or(self.kind).ok_or("Choose storage or a dryer.")?;
        if kind == PlaceKind::Dryer && self.parent_id.is_some() {
            return Err(
                "A dryer stands on its own; it cannot go inside another place.".to_string(),
            );
        }
        if self.capacity.is_some_and(|capacity| capacity < 1) {
            return Err(
                "It holds at least 1 spool. Leave it blank when it does not matter.".to_string(),
            );
        }
        Ok(CheckedPlace {
            name,
            kind,
            parent_id: self.parent_id,
            capacity: self.capacity,
        })
    }
}
