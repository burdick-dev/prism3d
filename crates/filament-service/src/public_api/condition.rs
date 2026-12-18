//! What is observed about a spool, through the public API (ADR 0021): filament a print used, and
//! what the spool weighs. Each needs `condition:write`, calls the same change the app's routes
//! do, and answers the spool as the contract gives it.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use filament::spool_change::Weighing;
use filament::spool_code::SpoolCode;
use rust_decimal::Decimal;
use serde_json::Map;
use serde_json::Value;

use super::Params;
use super::caller::Caller;
use super::problem::Problem;
use super::spool_actions::body;
use super::spool_request::Reading;
use super::spools::answered;
use super::units::grams;
use super::units::millimeters;
use crate::AppState;
use crate::client_usage;
use crate::client_usage::Amount;
use crate::client_usage::Print;
use crate::client_usage::Report;
use crate::client_usage::Reporter;
use crate::finishing;

const CONDITION: &str = "condition:write";

/// The outcomes a client may give a print.
const OUTCOMES: [&str; 4] = ["printing", "finished", "failed", "cancelled"];

/// A usage report's amount: a length by its unit, else a weight.
fn amount(value: Option<&Value>, reading: &mut Reading) -> Option<Amount> {
    let unit = value.and_then(|value| value["unit"].as_str());
    let read = if matches!(unit, Some("mm" | "m" | "ft")) {
        millimeters(value, "/amount").map(Amount::Millimeters)
    } else {
        grams(value, "/amount").map(Amount::Grams)
    };
    match read {
        Ok(Amount::Grams(number) | Amount::Millimeters(number)) if number <= 0.0 => {
            reading.wrong("/amount", "Report more than 0.");
            None
        }
        Ok(amount) => Some(amount),
        Err(error) => {
            reading.errors.push(error);
            None
        }
    }
}

/// A client's id for a report or a print: 1 to 128 characters.
fn id(value: Option<&Value>, pointer: &str, reading: &mut Reading) -> Option<String> {
    let id = value?
        .as_str()
        .filter(|id| (1..=128).contains(&id.chars().count()));
    if id.is_none() {
        reading.wrong(pointer, "Send an id of 1 to 128 characters.");
    }
    id.map(str::to_string)
}

/// A text member of `print`, when it is sent.
fn print_text(print: &Map<String, Value>, name: &str, reading: &mut Reading) -> Option<String> {
    let value = print.get(name)?;
    let text = value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    if text.is_none() {
        reading.wrong(&format!("/print/{name}"), "Send text.");
    }
    text.map(str::to_string)
}

/// The print a report belongs to.
fn print(value: &Value, reading: &mut Reading) -> Option<Print> {
    let known = ["id", "name", "printer", "outcome"];
    let members = reading.members(value, "/print", &known)?;
    let id = match members.get("id") {
        None => {
            reading.wrong("/print/id", "Send the print's id.");
            None
        }
        sent => id(sent, "/print/id", reading),
    };
    let name = print_text(members, "name", reading);
    let printer = print_text(members, "printer", reading);
    let outcome = print_text(members, "outcome", reading);
    if outcome
        .as_deref()
        .is_some_and(|outcome| !OUTCOMES.contains(&outcome))
    {
        reading.wrong(
            "/print/outcome",
            "Send printing, finished, failed or cancelled.",
        );
    }
    Some(Print {
        id: id?,
        name,
        printer,
        outcome,
    })
}

/// The report `form` from the client `client`, or each thing wrong with it.
pub(super) fn report_of(form: &Value, client: uuid::Uuid) -> Result<Report, Problem> {
    let mut reading = Reading::default();
    let members = reading.members(form, "", &["amount", "report_id", "print"]);
    let report = members.and_then(|members| {
        let amount = amount(members.get("amount"), &mut reading);
        let report_id = members
            .get("report_id")
            .and_then(|value| id(Some(value), "/report_id", &mut reading));
        let print = members
            .get("print")
            .and_then(|value| print(value, &mut reading));
        Some(Report {
            from: Reporter::Client(client),
            id: report_id,
            amount: amount?,
            print,
        })
    });
    match report {
        Some(report) if reading.errors.is_empty() => Ok(report),
        _ => Err(Problem::invalid(reading.errors)),
    }
}

pub async fn report_usage(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(CONDITION)?;
    let units = Params(params).only_units()?;
    let report = report_of(&body(form)?, caller.client)?;
    client_usage::report(&state, &code, &report).await?;
    answered(&state, &code, units).await
}

/// The weighing `form` asks for, or each thing wrong with it.
pub(super) fn weighing_of(form: &Value) -> Result<Weighing, Problem> {
    let mut reading = Reading::default();
    let members = reading.members(form, "", &["weight", "includes_spool"]);
    let weight = members.and_then(|members| {
        match grams(members.get("weight"), "/weight") {
            Ok(weight) if weight < 0.0 => reading.wrong("/weight", "Send 0 or more."),
            Ok(weight) => match Decimal::try_from(weight) {
                Ok(grams) => return Some(grams.round_dp(3)),
                Err(_) => reading.wrong("/weight", "The weight is too large."),
            },
            Err(error) => reading.errors.push(error),
        }
        None
    });
    let includes = form["includes_spool"].as_bool();
    if members.is_some() && includes.is_none() {
        reading.wrong("/includes_spool", "Send true or false.");
    }
    match (weight, includes) {
        (Some(grams), Some(includes)) if reading.errors.is_empty() => Ok(Weighing {
            scale_grams: includes.then_some(grams),
            remaining_grams: (!includes).then_some(grams),
        }),
        _ => Err(Problem::invalid(reading.errors)),
    }
}

pub async fn weigh(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
    form: Result<Json<Value>, JsonRejection>,
) -> Result<Response, Problem> {
    caller.needs(CONDITION)?;
    let units = Params(params).only_units()?;
    let weighing = weighing_of(&body(form)?)?;
    finishing::weigh_spool(&state, &code, &weighing, true).await?;
    answered(&state, &code, units).await
}

#[cfg(test)]
mod tests;
