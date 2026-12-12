//! Places as they physically are (ADR 0019): shelves and cabinets you add, each columns side by
//! side with rows, and dryers. Printers come from the workshop. Places do not nest. A spool on a
//! shelf or cabinet sits at a column and a row, or at no spot until someone says which.

use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

/// The places you add. Printers are not among them: each workshop printer is a place already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    Shelf,
    /// Storage with a door, which may have an active dehumidifier.
    Cabinet,
    Dryer,
}

impl PlaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shelf => "shelf",
            Self::Cabinet => "cabinet",
            Self::Dryer => "dryer",
        }
    }

    /// The kind stored as `kind`, when it is one you add.
    pub fn parse(kind: &str) -> Option<Self> {
        match kind {
            "shelf" => Some(Self::Shelf),
            "cabinet" => Some(Self::Cabinet),
            "dryer" => Some(Self::Dryer),
            _ => None,
        }
    }

    /// Whether spools in it sit at a column and a row.
    pub fn has_grid(self) -> bool {
        matches!(self, Self::Shelf | Self::Cabinet)
    }
}

/// The Add a place and Edit place forms as they are sent. An edit leaves the kind as it was.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlaceForm {
    pub name: String,
    pub kind: Option<PlaceKind>,
    /// How many columns stand side by side; 1 when left out.
    pub columns: Option<i32>,
    /// How many rows each column has; 1 when left out.
    pub rows: Option<i32>,
    /// Whether a cabinet has an active dehumidifier.
    pub dehumidifier: Option<bool>,
}

/// The columns and rows of a shelf or cabinet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
}

/// A place form that keeps the rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedPlace {
    pub name: String,
    pub kind: PlaceKind,
    /// Set for a shelf or cabinet, and only for them.
    pub grid: Option<Grid>,
    pub dehumidifier: bool,
}

/// The longest name a place card shows without breaking its layout.
pub const LONGEST_NAME: usize = 60;

/// The most columns, and the most rows, a shelf or cabinet can have.
pub const MOST: i32 = 99;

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
        let kind = kind
            .or(self.kind)
            .ok_or("Choose a shelf, a cabinet or a dryer.")?;
        let grid = if kind.has_grid() {
            let columns = self.columns.unwrap_or(1);
            let rows = self.rows.unwrap_or(1);
            if !(1..=MOST).contains(&columns) || !(1..=MOST).contains(&rows) {
                return Err(format!(
                    "It has 1 to {MOST} columns, and each column 1 to {MOST} rows."
                ));
            }
            Some(Grid { columns, rows })
        } else {
            if self.columns.is_some() || self.rows.is_some() {
                return Err("A dryer has no columns or rows.".to_string());
            }
            None
        };
        let dehumidifier = self.dehumidifier.unwrap_or(false);
        if dehumidifier && kind != PlaceKind::Cabinet {
            return Err("Only a cabinet has a dehumidifier.".to_string());
        }
        Ok(CheckedPlace {
            name,
            kind,
            grid,
            dehumidifier,
        })
    }
}

/// Where a spool sits on a shelf or cabinet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Spot {
    pub column: i32,
    pub row: i32,
}

/// Where a spool is going, as a move sends it: a place, and a spot in it or none.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Destination {
    /// The place; none takes the spool out of every place.
    pub place_id: Option<Uuid>,
    /// Left out when the place has one column.
    pub column: Option<i32>,
    pub row: Option<i32>,
}

/// The spot a move asks for in a place with `grid`, or none when it asks for none. A place with
/// one column needs only the row.
pub fn check_spot(
    grid: Option<Grid>,
    column: Option<i32>,
    row: Option<i32>,
) -> Result<Option<Spot>, String> {
    let Some(grid) = grid else {
        return match (column, row) {
            (None, None) => Ok(None),
            _ => Err("Only a shelf or a cabinet has columns and rows.".to_string()),
        };
    };
    let Some(row) = row else {
        return match column {
            None => Ok(None),
            Some(_) => Err("Choose a row as well as a column.".to_string()),
        };
    };
    let column = match column {
        Some(column) => column,
        None if grid.columns == 1 => 1,
        None => return Err("Choose a column as well as a row.".to_string()),
    };
    if !(1..=grid.columns).contains(&column) || !(1..=grid.rows).contains(&row) {
        return Err(format!(
            "It has {} column{} and {} row{}.",
            grid.columns,
            if grid.columns == 1 { "" } else { "s" },
            grid.rows,
            if grid.rows == 1 { "" } else { "s" },
        ));
    }
    Ok(Some(Spot { column, row }))
}
