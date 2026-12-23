//! Places through the public API (ADR 0021): shelves, cabinets, dryers, AMS units and external
//! holders in the workshop's order, each by its code. Needs `places:read`. The places listed are
//! the ones the app's Places page lists; the place used-up spools go to is not one.

use std::collections::HashMap;

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Response;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

use super::Params;
use super::caller::Caller;
use super::problem::FieldError;
use super::problem::Problem;
use super::tagged;
use crate::AppState;
use crate::printer_places::shown_holder;

const SCOPE: &str = "places:read";
const KINDS: [&str; 5] = ["shelf", "cabinet", "dryer", "ams", "external"];

#[derive(Debug, sqlx::FromRow)]
struct Row {
    code: String,
    name: String,
    kind: String,
    column_count: Option<i32>,
    row_count: Option<i32>,
    position_count: Option<i32>,
    dehumidifier: bool,
    printer_id: Option<Uuid>,
    printer_name: Option<String>,
    spool_count: i64,
}

/// The places a client reads, in the workshop's order, then by name: all of them, or the one
/// with `code`.
async fn rows(state: &AppState, code: Option<&str>) -> Result<Vec<Row>, sqlx::Error> {
    state.reconcile_moves().await?;
    if !state.mode.has_printers() {
        return sqlx::query_as(
            "select p.code, p.name, p.kind, p.column_count, p.row_count, p.position_count, \
             p.dehumidifier, p.printer_id, null::text as printer_name, \
             (select count(*) from spools s where s.place_id = p.id and s.archived_at is null) \
             as spool_count from places p where ($1::text is null or p.code = $1) \
             and p.kind in ('shelf', 'cabinet', 'dryer') order by p.position, lower(p.name), p.id",
        )
        .bind(code)
        .fetch_all(&state.pool)
        .await;
    }
    sqlx::query_as(concat!(
        "select p.code, place_name(p.name, p.label, pr.name) as name, p.kind, p.column_count, \
         p.row_count, p.position_count, p.dehumidifier, p.printer_id, pr.name as printer_name, \
         (select count(*) from spools s where s.place_id = p.id and s.archived_at is null) \
         as spool_count \
         from places p left join filament_machine_display pr on pr.id = p.printer_id \
         where ($1::text is null or p.code = $1) \
         and (p.kind in ('shelf', 'cabinet', 'dryer', 'ams') or (p.kind = 'external' and ",
        shown_holder!(),
        ")) order by p.position, lower(place_name(p.name, p.label, pr.name)), p.id",
    ))
    .bind(code)
    .fetch_all(&state.pool)
    .await
}

/// Each place a client may name, as its code and name, in the workshop's order: the places the
/// list answers, for the Spoolman-compatible API's locations (ADR 0014).
pub(crate) async fn named(state: &AppState) -> Result<Vec<(String, String)>, sqlx::Error> {
    let places = rows(state, None).await?;
    Ok(places.into_iter().map(|row| (row.code, row.name)).collect())
}

/// A place as the contract's `Place` gives it.
fn answer(row: &Row) -> Value {
    let grid = match (row.column_count, row.row_count) {
        (Some(columns), Some(rows)) => json!({ "columns": columns, "rows": rows }),
        _ => Value::Null,
    };
    let printer = match (row.printer_id, &row.printer_name) {
        (Some(id), Some(name)) => json!({ "id": id, "name": name }),
        _ => Value::Null,
    };
    json!({
        "code": row.code,
        "name": row.name,
        "kind": row.kind,
        "grid": grid,
        "positions": if row.kind == "ams" { json!(row.position_count) } else { Value::Null },
        "dehumidifier": row.kind == "cabinet" && row.dehumidifier,
        "printer": printer,
        "spool_count": row.spool_count,
    })
}

pub async fn list(
    caller: Caller,
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<axum::Json<Value>, Problem> {
    caller.needs(SCOPE)?;
    let params = Params(params);
    let mut errors = Vec::new();
    let page = params.page(&mut errors);
    let kind = params.get("kind");
    if let Some(kind) = kind.filter(|kind| !KINDS.contains(kind)) {
        errors.push(FieldError::parameter(
            "kind",
            format!("{kind} is not a kind of place. Send shelf, cabinet, dryer, ams or external."),
        ));
    }
    if !errors.is_empty() {
        return Err(Problem::invalid(errors));
    }
    let places: Vec<Row> = rows(&state, None)
        .await?
        .into_iter()
        .filter(|row| kind.is_none_or(|kind| row.kind == kind))
        .collect();
    let items: Vec<Value> = places
        .iter()
        .skip(page.offset)
        .take(page.limit)
        .map(answer)
        .collect();
    let next = page.next(items.len(), places.len());
    Ok(axum::Json(json!({ "items": items, "next": next })))
}

pub async fn one(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Response, Problem> {
    caller.needs(SCOPE)?;
    let code = crate::places::normal(&code);
    let place = rows(&state, Some(&code))
        .await?
        .pop()
        .ok_or_else(|| Problem::not_found(format!("No place has the code {code}.")))?;
    let answer = answer(&place);
    Ok(tagged(&answer, answer.clone()))
}
