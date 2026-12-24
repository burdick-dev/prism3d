//! What a client sends to record or correct a drying run through the public API (ADR 0021), read
//! into the app's own forms. Every wrong value is named, at its JSON Pointer, in one 422.

use chrono::DateTime;
use chrono::Utc;
use filament::spool_code::SpoolCode;
use serde_json::Value;

use super::drying_runs::Row;
use super::problem::Problem;
use super::spool_request::Reading;
use super::units::celsius;
use super::units::minutes;
use crate::drying::NewRun;
use crate::drying::Timing;
use crate::number::seconds;
use crate::number::whole;

/// A time, such as `2026-12-10T20:00:00Z`.
fn time(value: Option<&Value>, pointer: &str, reading: &mut Reading) -> Option<DateTime<Utc>> {
    let parsed = value
        .and_then(Value::as_str)
        .and_then(|time| DateTime::parse_from_rfc3339(time).ok());
    if parsed.is_none() {
        reading.wrong(pointer, "Send a time, such as 2026-12-10T20:00:00Z.");
    }
    parsed.map(|time| time.with_timezone(&Utc))
}

/// A temperature in whole degrees Celsius, as runs keep it.
fn temperature(value: Option<&Value>, reading: &mut Reading) -> Option<i32> {
    match celsius(value, "/temperature") {
        // Runs are 1 to 150 °C, which the change checks; a value far outside is refused here.
        Ok(celsius) if celsius.abs() < 10_000.0 => whole(celsius),
        Ok(_) => {
            reading.wrong("/temperature", "Send a temperature from 1 to 150 °C.");
            None
        }
        Err(error) => {
            reading.errors.push(error);
            None
        }
    }
}

/// A duration in hours, as the app's forms take it.
fn hours(value: Option<&Value>, reading: &mut Reading) -> Option<f64> {
    minutes(value, "/duration")
        .map(|minutes| minutes / 60.0)
        .map_err(|error| reading.errors.push(error))
        .ok()
}

/// Notes, when they are text; `null` and blank text are none.
fn notes(value: &Value, reading: &mut Reading) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => Some(
            Some(text.trim())
                .filter(|text| !text.is_empty())
                .map(str::to_string),
        ),
        _ => {
            reading.wrong("/notes", "Send text, or null.");
            None
        }
    }
}

/// The spools of a new run, by code.
fn spools(value: Option<&Value>, reading: &mut Reading) -> Vec<SpoolCode> {
    let codes: Option<Vec<SpoolCode>> = value.and_then(Value::as_array).and_then(|codes| {
        codes
            .iter()
            .map(|code| code.as_str().map(SpoolCode::from))
            .collect()
    });
    match codes.filter(|codes| !codes.is_empty()) {
        Some(codes) => codes,
        None => {
            reading.wrong("/spools", "Send the codes of the spools that were dried.");
            Vec::new()
        }
    }
}

/// The dryer's code, or `None` for somewhere else.
fn place(value: Option<&Value>, reading: &mut Reading) -> Option<String> {
    match value {
        Some(Value::String(code)) => Some(code.clone()),
        Some(Value::Null) => None,
        _ => {
            reading.wrong(
                "/place",
                "Send the dryer's code, or null for somewhere else.",
            );
            None
        }
    }
}

fn refused<T>(reading: Reading) -> Result<T, Problem> {
    Err(Problem::invalid(reading.errors))
}

/// The run `form` records, or each thing wrong with it.
pub fn new_run(form: &Value) -> Result<NewRun, Problem> {
    let mut reading = Reading::default();
    let known = [
        "spools",
        "place",
        "started_at",
        "temperature",
        "duration",
        "notes",
    ];
    let Some(members) = reading.members(form, "", &known) else {
        return refused(reading);
    };
    let spools = spools(members.get("spools"), &mut reading);
    let place = place(members.get("place"), &mut reading);
    let started_at = time(members.get("started_at"), "/started_at", &mut reading);
    let temperature_celsius = temperature(members.get("temperature"), &mut reading);
    let hours = hours(members.get("duration"), &mut reading);
    let notes = members
        .get("notes")
        .and_then(|value| notes(value, &mut reading))
        .flatten();
    match (started_at, temperature_celsius, hours) {
        (Some(started_at), Some(temperature_celsius), Some(hours)) if reading.errors.is_empty() => {
            let timing = Timing {
                temperature_celsius,
                hours,
                started_at,
            };
            Ok(NewRun::new(place, spools, timing, notes))
        }
        _ => refused(reading),
    }
}

/// The run `now` with `patch` made to it, and its notes when the patch sets them: `Some(None)`
/// clears them. A member left out keeps its value.
pub fn correction(patch: &Value, now: &Row) -> Result<(Timing, Option<Option<String>>), Problem> {
    let mut reading = Reading::default();
    let known = ["started_at", "temperature", "duration", "notes"];
    let Some(members) = reading.members(patch, "", &known) else {
        return refused(reading);
    };
    let started_at = match members.get("started_at") {
        None => Some(now.started_at),
        sent => time(sent, "/started_at", &mut reading),
    };
    let temperature_celsius = match members.get("temperature") {
        None => now.temperature_celsius,
        sent => temperature(sent, &mut reading),
    };
    let hours = match members.get("duration") {
        None => now
            .duration_seconds
            .map(|count| seconds(count).as_secs_f64() / 3600.0),
        sent => hours(sent, &mut reading),
    };
    let notes = members
        .get("notes")
        .and_then(|value| notes(value, &mut reading));
    match (started_at, temperature_celsius, hours) {
        (Some(started_at), Some(temperature_celsius), Some(hours)) if reading.errors.is_empty() => {
            let timing = Timing {
                temperature_celsius,
                hours,
                started_at,
            };
            Ok((timing, notes))
        }
        _ => refused(reading),
    }
}

#[cfg(test)]
mod tests;
