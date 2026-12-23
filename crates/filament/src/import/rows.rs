//! A CSV or JSON export as rows of named text values, so each source reads both the same way.

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::Value;

use super::Fault;
use super::Refused;
use super::Source;
use crate::details::hex_color;

/// The largest file read, far past any real export: a thousand spools are under a megabyte.
pub const MAX_FILE: usize = 8 * 1024 * 1024;
/// The most spools one file may hold.
pub const MAX_SPOOLS: usize = 10_000;

/// The spools in a file, each as its values by key, with the keys the file has.
pub(super) struct Table {
    pub rows: Vec<Row>,
    /// Every key the file has: the CSV header, or each JSON spool's keys.
    pub keys: Vec<String>,
    /// The file is CSV, not JSON.
    pub csv: bool,
}

/// One spool's values, by key. A nested JSON value's key is its path, such as `filament.name`.
pub(super) struct Row {
    /// How a refusal names the row: `Row 12` of a CSV file, counting its header, or `Spool 3` of
    /// a JSON file.
    pub place: String,
    fields: Vec<(String, String)>,
}

impl Table {
    /// Reads `file` as JSON when it starts with `[` or `{`, and as CSV otherwise.
    pub fn read(file: &[u8], source: Source) -> Result<Self, Refused> {
        if file.len() > MAX_FILE {
            return Err(Refused::of(
                Fault::TooLarge,
                format!(
                    "The file is larger than {} MB, too large to be a spool export.",
                    MAX_FILE / 1024 / 1024
                ),
            ));
        }
        let file = file.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(file);
        match file.iter().find(|byte| !byte.is_ascii_whitespace()) {
            None => Err(Refused::of(Fault::Empty, "The file is empty.")),
            Some(b'[' | b'{') => json(file, source),
            Some(_) => csv(file),
        }
    }

    /// This table, when it is an empty JSON list or has, for each of `needs`, one of its keys.
    /// Otherwise `words` refuse it.
    pub fn expect(self, needs: &[&[&str]], words: &str) -> Result<Self, Refused> {
        let empty_json = !self.csv && self.rows.is_empty();
        let has_all = needs
            .iter()
            .all(|keys| keys.iter().any(|key| self.has(&[key])));
        (empty_json || has_all)
            .then_some(self)
            .ok_or_else(|| Refused::of(Fault::NotThisExport, words))
    }

    /// Changes every value of a CSV file with `change`, and leaves a JSON file's alone.
    pub fn map_csv_values(&mut self, change: impl Fn(&str) -> String) {
        let rows = if self.csv {
            &mut self.rows[..]
        } else {
            &mut []
        };
        for row in rows {
            row.map_values(&change);
        }
    }

    /// Whether the file has every one of `keys`, or for each a key starting with it and a dot.
    pub fn has(&self, keys: &[&str]) -> bool {
        keys.iter().all(|wanted| {
            self.keys.iter().any(|key| {
                key == wanted
                    || key
                        .strip_prefix(wanted)
                        .is_some_and(|rest| rest.starts_with('.'))
            })
        })
    }
}

fn json(file: &[u8], source: Source) -> Result<Table, Refused> {
    let not_export = || {
        Refused::of(
            Fault::NotAList,
            format!(
                "This JSON file is not a list of spools exported from {}.",
                source.name()
            ),
        )
    };
    let value: Value = serde_json::from_slice(file).map_err(|_not_json| not_export())?;
    // The 3D Filament Profiles API answers `{data, as_of}`; a list may also sit under `spools`.
    let list = match value {
        Value::Object(mut object) => ["data", "spools"]
            .iter()
            .find_map(|key| object.remove(*key))
            .unwrap_or(Value::Null),
        list => list,
    };
    let Value::Array(list) = list else {
        return Err(not_export());
    };
    if list.len() > MAX_SPOOLS {
        return Err(too_many());
    }
    let mut table = Table {
        rows: Vec::new(),
        keys: Vec::new(),
        csv: false,
    };
    for (index, spool) in list.into_iter().enumerate() {
        let Value::Object(_) = spool else {
            return Err(not_export());
        };
        let mut fields = Vec::new();
        flatten("", spool, &mut fields);
        table.keys.extend(fields.iter().map(|(key, _)| key.clone()));
        table.rows.push(Row {
            place: format!("Spool {}", index + 1),
            fields,
        });
    }
    table.keys.sort();
    table.keys.dedup();
    Ok(table)
}

/// `value` as text values by key path. Null is left out, and a list becomes its items joined
/// by commas.
fn flatten(prefix: &str, value: Value, fields: &mut Vec<(String, String)>) {
    match value {
        Value::Null => {}
        Value::Object(object) => {
            for (key, value) in object {
                flatten(&format!("{prefix}{key}."), value, fields);
            }
        }
        value => {
            let key = prefix.strip_suffix('.').unwrap_or(prefix).to_string();
            fields.push((key, text(value)));
        }
    }
}

fn text(value: Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text,
        Value::Array(items) => items
            .into_iter()
            .map(text)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>()
            .join(","),
        other => other.to_string(),
    }
}

fn too_many() -> Refused {
    Refused::of(
        Fault::TooManySpools,
        format!("The file has more than {MAX_SPOOLS} spools."),
    )
}

fn csv(file: &[u8]) -> Result<Table, Refused> {
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(file);
    let unreadable = |error: csv::Error| {
        let line = error.position().map_or(1, csv::Position::line);
        Refused::new(format!("Row {line}: the file does not read as CSV."))
    };
    let keys: Vec<String> = reader
        .headers()
        .map_err(unreadable)?
        .iter()
        .map(|key| key.trim().to_string())
        .collect();
    let mut rows = Vec::new();
    for (index, record) in reader.records().enumerate() {
        if index == MAX_SPOOLS {
            return Err(too_many());
        }
        let record = record.map_err(unreadable)?;
        let row = index + 2;
        if record.len() > keys.len() {
            return Err(Refused::new(format!(
                "Row {row}: it has more values than the file has columns."
            )));
        }
        let fields = keys
            .iter()
            .cloned()
            .zip(record.iter().map(str::to_string))
            .collect();
        rows.push(Row {
            place: format!("Row {row}"),
            fields,
        });
    }
    Ok(Table {
        rows,
        keys,
        csv: true,
    })
}

impl Row {
    /// The trimmed value of the first of `keys` that has one, with its key. Every one of `keys`
    /// is taken, so none is left over for [`Row::rest`].
    pub fn first<K: AsRef<str>>(&mut self, keys: &[K]) -> Option<(String, String)> {
        let wanted = |name: &String| keys.iter().any(|key| name == key.as_ref());
        let (taken, kept) = std::mem::take(&mut self.fields)
            .into_iter()
            .partition::<Vec<_>, _>(|(name, _)| wanted(name));
        self.fields = kept;
        keys.iter().find_map(|key| {
            taken
                .iter()
                .find(|(name, value)| name == key.as_ref() && !value.trim().is_empty())
                .map(|(name, value)| (name.clone(), value.trim().to_string()))
        })
    }

    /// The trimmed text of the first of `keys` that has one.
    pub fn text<K: AsRef<str>>(&mut self, keys: &[K]) -> Option<String> {
        self.first(keys).map(|(_, value)| value)
    }

    pub fn decimal<K: AsRef<str>>(&mut self, keys: &[K]) -> Result<Option<Decimal>, Refused> {
        self.first(keys)
            .map(|(key, value)| {
                Decimal::from_str(&value)
                    .or_else(|_| Decimal::from_scientific(&value))
                    .map(|number| number.normalize())
                    .map_err(|_not_a_number| self.refuse(&key, &value, "a number"))
            })
            .transpose()
    }

    /// A date, from a date or the date part of a time, such as `2024-05-01 12:00:00`.
    pub fn date<K: AsRef<str>>(&mut self, keys: &[K]) -> Result<Option<NaiveDate>, Refused> {
        self.first(keys)
            .map(|(key, value)| {
                let cut = value.len().min(10);
                value
                    .is_char_boundary(cut)
                    .then(|| value.split_at(cut))
                    .filter(|(_, time)| time.is_empty() || time.starts_with([' ', 'T']))
                    .and_then(|(day, _)| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
                    .ok_or_else(|| self.refuse(&key, &value, "a date"))
            })
            .transpose()
    }

    /// Hex colors, from one or several joined by commas, each with or without `#`, written as
    /// the catalog writes them. A hex with an alpha channel loses it.
    pub fn hexes<K: AsRef<str>>(&mut self, keys: &[K]) -> Result<Vec<String>, Refused> {
        let Some((key, value)) = self.first(keys) else {
            return Ok(Vec::new());
        };
        value
            .split(',')
            .map(str::trim)
            .filter(|hex| !hex.is_empty())
            .map(|hex| {
                let digits = hex.trim_start_matches('#');
                // An alpha channel is dropped once all eight digits read as hex.
                let opaque = digits
                    .get(..6)
                    .filter(|_| digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_hexdigit()));
                hex_color(opaque.unwrap_or(digits))
                    .map_err(|_not_hex| self.refuse(&key, &value, "a hex color"))
            })
            .collect()
    }

    /// Yes or no, from `true`, `false`, `1`, `0`, `yes` or `no` in any case. Blank is no.
    pub fn flag(&mut self, key: &str) -> Result<bool, Refused> {
        let Some((key, value)) = self.first(&[key]) else {
            return Ok(false);
        };
        match value.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            _ => Err(self.refuse(&key, &value, "yes or no")),
        }
    }

    /// The words refusing `value` of `key`, which is not `what`.
    pub fn refuse(&self, key: &str, value: &str, what: &str) -> Refused {
        Refused::new(format!("{}: {key} \"{value}\" is not {what}.", self.place))
    }

    /// Changes every value with `change`.
    pub fn map_values(&mut self, change: impl Fn(&str) -> String) {
        for (_, value) in &mut self.fields {
            *value = change(value);
        }
    }

    /// The trimmed value of the first of `keys` that has one, with its key, left in the row.
    pub fn peek(&self, keys: &[&str]) -> Option<(String, String)> {
        keys.iter().find_map(|key| {
            self.fields
                .iter()
                .find(|(name, value)| name == key && !value.trim().is_empty())
                .map(|(name, value)| (name.clone(), value.trim().to_string()))
        })
    }

    /// Gives the value under `key` the key `new`, where it is, so [`Row::rest`] labels it so.
    pub fn rename(&mut self, key: &str, new: &str) {
        for (name, _) in &mut self.fields {
            if name == key {
                *name = new.to_string();
            }
        }
    }

    /// Every value not yet taken that is not blank, by key, in file order.
    pub fn rest(self) -> Vec<(String, String)> {
        self.fields
            .into_iter()
            .map(|(key, value)| (key, value.trim().to_string()))
            .filter(|(_, value)| !value.is_empty())
            .collect()
    }
}

/// A key as a label a person reads: `filament.article_number` reads `Filament article number`,
/// and an extra field's key, such as `extra.nozzle_size`, reads as its own name, `Nozzle size`.
pub(super) fn label(key: &str) -> String {
    let name = key.rsplit_once("extra.").map_or(key, |(_, name)| name);
    let words: Vec<&str> = name
        .split(['.', '_', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| if word == "id" { "ID" } else { word })
        .collect();
    let words = words.join(" ");
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}
