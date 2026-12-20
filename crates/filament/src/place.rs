//! Places as they physically are (ADR 0019): shelves and cabinets you add, each columns side by
//! side with rows, and dryers; and the AMS units and external holders the workshop's printers
//! report. Places do not nest. A spool on a shelf or cabinet sits at a column and a row, and one
//! in an AMS at a position, or at none until someone says which.

use serde::Deserialize;
use serde::Serialize;

/// The places you add. AMS units and external holders are not among them: they come from what
/// the printers report.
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

/// A place's name, trimmed, when it is not blank and fits a place card.
pub fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Give the place a name.".to_string());
    }
    if name.chars().count() > LONGEST_NAME {
        return Err(format!("Keep the name to {LONGEST_NAME} characters."));
    }
    Ok(name)
}

impl PlaceForm {
    /// Checks the form; `kind` is the place's kind when it is being edited.
    pub fn check(self, kind: Option<PlaceKind>) -> Result<CheckedPlace, String> {
        let name = check_name(&self.name)?;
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

    /// The new name of an AMS, the one thing about it a person changes.
    pub fn rename(self) -> Result<String, String> {
        if self.kind.is_some()
            || self.columns.is_some()
            || self.rows.is_some()
            || self.dehumidifier.is_some()
        {
            return Err("An AMS keeps its kind and positions. Only its name changes.".to_string());
        }
        check_name(&self.name)
    }
}

/// Where a spool sits on a shelf or cabinet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Spot {
    pub column: i32,
    pub row: i32,
}

/// Where a spool is going, as a move sends it: a place, and a spot or position in it or none.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Destination {
    /// The place's code; none takes the spool out of every place.
    pub place: Option<String>,
    /// Left out when the place has one column.
    pub column: Option<i32>,
    pub row: Option<i32>,
    /// A position in an AMS.
    pub position: Option<i32>,
}

impl Destination {
    /// Check an arrival before looking up a physical place. Holding has no spots or positions.
    pub fn arrival_refusal(&self, spools: usize) -> Option<String> {
        if self.place.is_none() {
            return check_spot(None, self.column, self.row)
                .err()
                .or_else(|| check_position(None, self.position).err());
        }
        (spools > 1 && self.position.is_some())
            .then(|| "Only one spool can take an AMS position.".to_string())
    }
}

/// The position a move asks for in a place with `positions`, which only an AMS has, or none when
/// it asks for none.
pub fn check_position(
    positions: Option<i32>,
    position: Option<i32>,
) -> Result<Option<i32>, String> {
    let Some(position) = position else {
        return Ok(None);
    };
    let Some(positions) = positions else {
        return Err("Only an AMS has positions.".to_string());
    };
    if !(1..=positions).contains(&position) {
        return Err(format!(
            "It has {positions} position{}.",
            if positions == 1 { "" } else { "s" }
        ));
    }
    Ok(Some(position))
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
