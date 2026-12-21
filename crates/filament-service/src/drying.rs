//! Drying runs typed by a person (#123 step 5.6; Figma Record drying 160:2684, Edit drying
//! 213:3117, Drying card 143:2387). A run says when, how hot and how long, which spools were in it,
//! and the dryer it was in, or none for somewhere else such as an oven. Recording a run moves no
//! spool, and it is not a change to the spool: the spool's page lists it on its Drying card only.
//! Runs an AMS records (`ams_drying`) are listed with them, and cannot be edited.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::DateTime;
use chrono::TimeDelta;
use chrono::Utc;
use filament::spool_code::SpoolCode;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::spool_name::spool_name;

/// The hottest a typed run may be. Filament dryers and ovens used for filament stay below it.
const HOTTEST: i32 = 150;

/// The longest a typed run may be: a week.
const LONGEST_HOURS: f64 = 168.0;

/// How far ahead of the service's clock a start may be, for a phone whose clock runs fast.
const CLOCK_SLACK: TimeDelta = TimeDelta::minutes(5);

/// How hot, how long and when: what Record drying and Edit drying both send.
#[derive(Debug, Clone, Deserialize)]
pub struct Timing {
    pub temperature_celsius: i32,
    pub hours: f64,
    pub started_at: DateTime<Utc>,
}

impl Timing {
    /// The run's length in seconds, once each value is one a person could mean.
    fn seconds(&self) -> Result<i64, Failure> {
        if !(1..=HOTTEST).contains(&self.temperature_celsius) {
            return Err(Failure::Refused(format!(
                "Type a temperature from 1 to {HOTTEST} °C."
            )));
        }
        if !(self.hours > 0.0 && self.hours <= LONGEST_HOURS) {
            return Err(Failure::Refused(format!(
                "Type how long it dried, up to {LONGEST_HOURS} h."
            )));
        }
        if self.started_at > Utc::now() + CLOCK_SLACK {
            return Err(Failure::Refused(
                "A drying run can't start in the future.".to_string(),
            ));
        }
        // Whole seconds; at least one, so a very short run is still a run.
        Ok(((self.hours * 3600.0).round() as i64).max(1))
    }
}

#[derive(Debug, Deserialize)]
pub struct NewRun {
    /// A dryer's code, or none for somewhere else.
    place: Option<String>,
    /// The spools in it, by code.
    spools: Vec<SpoolCode>,
    #[serde(flatten)]
    timing: Timing,
    notes: Option<String>,
}

/// Records one run for every spool in it.
pub async fn record(
    State(state): State<AppState>,
    form: Result<Json<NewRun>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let id = record_run(&state, &form).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

impl NewRun {
    pub fn new(
        place: Option<String>,
        spools: Vec<SpoolCode>,
        timing: Timing,
        notes: Option<String>,
    ) -> Self {
        Self {
            place,
            spools,
            timing,
            notes,
        }
    }
}

/// Records the run `form`, for the app and the public API alike, and answers its id.
pub async fn record_run(state: &AppState, form: &NewRun) -> Result<Uuid, Failure> {
    let seconds = form.timing.seconds()?;
    let mut codes: Vec<&str> = form.spools.iter().map(|code| code.as_str()).collect();
    codes.sort_unstable();
    codes.dedup();
    if codes.is_empty() {
        return Err(Failure::Refused("Pick a spool.".to_string()));
    }
    let notes = form
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|notes| !notes.is_empty());
    let mut change = state.pool.begin().await?;
    let place = match &form.place {
        Some(code) => Some(dryer(&mut change, code).await?),
        None => None,
    };
    let spools = in_use(&mut change, &codes).await?;
    let id: Uuid = sqlx::query_scalar(
        "insert into drying_entries (id, place_id, started_at, temperature_celsius, \
         duration_seconds, notes) values (gen_random_uuid(), $1, $2, $3, $4, $5) returning id",
    )
    .bind(place)
    .bind(form.timing.started_at)
    .bind(form.timing.temperature_celsius)
    .bind(seconds)
    .bind(notes)
    .fetch_one(&mut *change)
    .await?;
    sqlx::query(
        "insert into drying_entry_spools (drying_entry_id, spool_id) select $1, unnest($2::uuid[])",
    )
    .bind(id)
    .bind(&spools)
    .execute(&mut *change)
    .await?;
    change.commit().await?;
    Ok(id)
}

/// Changes how hot, how long and when a run was. Its spools and its dryer stay.
pub async fn edit(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    form: Result<Json<Timing>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    correct(&mut change, id, &form, None).await?;
    change.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Corrects the run `id` to `timing`, and its notes when `notes` is given: `Some(None)` clears
/// them. A run an AMS recorded is refused.
pub async fn correct(
    change: &mut PgConnection,
    id: Uuid,
    timing: &Timing,
    notes: Option<Option<&str>>,
) -> Result<(), Failure> {
    let seconds = timing.seconds()?;
    let notes = notes.map(|notes| notes.map(str::trim).filter(|notes| !notes.is_empty()));
    let changed = sqlx::query(
        "update drying_entries set temperature_celsius = $2, duration_seconds = $3, \
         started_at = $4, notes = case when $5 then $6 else notes end, \
         updated_at = clock_timestamp() where id = $1 and ams_spot_id is null",
    )
    .bind(id)
    .bind(timing.temperature_celsius)
    .bind(seconds)
    .bind(timing.started_at)
    .bind(notes.is_some())
    .bind(notes.flatten())
    .execute(&mut *change)
    .await?;
    if changed.rows_affected() == 0 {
        let from_ams: Option<bool> =
            sqlx::query_scalar("select ams_spot_id is not null from drying_entries where id = $1")
                .bind(id)
                .fetch_optional(&mut *change)
                .await?;
        return Err(match from_ams {
            Some(_) => {
                Failure::Conflict("The AMS recorded this run, so it can't be edited.".to_string())
            }
            None => Failure::NotFound("No drying run has that id.".to_string()),
        });
    }
    Ok(())
}

/// The id of the dryer with `code`, refusing a place that is not a dryer. A run somewhere else
/// names no place.
async fn dryer(change: &mut PgConnection, code: &str) -> Result<Uuid, Failure> {
    let found: Option<(Uuid, String)> =
        sqlx::query_as("select id, kind from places where code = $1")
            .bind(crate::places::normal(code))
            .fetch_optional(&mut *change)
            .await?;
    match found {
        None => Err(crate::places::no_place()),
        Some((id, kind)) if kind == "dryer" => Ok(id),
        Some(_) => Err(Failure::Refused(
            "Pick a dryer, or Somewhere else.".to_string(),
        )),
    }
}

/// Why the spool `code` can't be dried: a conflict while it is on order, as every change that
/// needs it in hand is, and a refusal once it is used up.
fn not_dried(code: &str, unready: &str, stored: &Stored) -> Failure {
    let text = format!(
        "Spool {} {unready}, so it can't be dried.",
        spool_name(code, stored)
    );
    if unready == "is on order" {
        return Failure::Conflict(text);
    }
    Failure::Refused(text)
}

/// The ids of the spools with `codes`, each one neither used up nor on order.
async fn in_use(change: &mut PgConnection, codes: &[&str]) -> Result<Vec<Uuid>, Failure> {
    let found: Vec<(String, Uuid, Option<String>, sqlx::types::Json<Stored>)> =
        sqlx::query_as(concat!(
            "select s.code, s.id, case when s.on_order then 'is on order' \
             when s.archived_at is not null then 'is used up' end, ",
            stored!(),
            " from spools s where s.code = any($1)"
        ))
        .bind(codes)
        .fetch_all(&mut *change)
        .await?;
    let by_code: HashMap<String, (Uuid, Option<String>, sqlx::types::Json<Stored>)> = found
        .into_iter()
        .map(|(code, id, unready, stored)| (code, (id, unready, stored)))
        .collect();
    codes
        .iter()
        .map(|code| match by_code.get(*code) {
            None => Err(Failure::NotFound(format!("No spool has the code {code}."))),
            Some((_, Some(unready), stored)) => Err(not_dried(code, unready, &stored.0)),
            Some((id, None, _)) => Ok(*id),
        })
        .collect()
}

#[derive(Debug, sqlx::FromRow)]
struct RunRow {
    id: Uuid,
    requested_spools: Vec<Uuid>,
    place_code: Option<String>,
    place_name: Option<String>,
    started_at: DateTime<Utc>,
    temperature_celsius: Option<i32>,
    hours: Option<f64>,
    notes: Option<String>,
    updated_at: DateTime<Utc>,
    from_ams: bool,
    unit: Option<String>,
    codes: Vec<String>,
    details: Vec<sqlx::types::Json<Stored>>,
}

/// A spool in a run, as the run names it: "Cherry Red · M2FZC".
#[derive(Debug, Clone, Serialize)]
pub struct RunSpool {
    code: String,
    /// `None` while the spool has no copy of a catalog color.
    color: Option<String>,
}

/// One run as a spool's Drying card lists it.
#[derive(Debug, Clone, Serialize)]
pub struct Run {
    id: Uuid,
    /// The dryer, or `None` for somewhere else.
    place: Option<RunPlace>,
    started_at: DateTime<Utc>,
    temperature_celsius: Option<i32>,
    /// How long it dried; `None` while an AMS is still drying it.
    hours: Option<f64>,
    pub(crate) notes: Option<String>,
    /// When it was recorded or last corrected, so the page can tell an older read of it.
    updated_at: DateTime<Utc>,
    /// Whether an AMS recorded it, rather than a person.
    from_ams: bool,
    /// The AMS as its printer names it, such as "AMS 3H", for a run an AMS recorded.
    unit: Option<String>,
    /// Every spool in the run, this one too, in the order they were added.
    spools: Vec<RunSpool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunPlace {
    code: String,
    name: String,
}

// Only the bundled query may reference the workshop's AMS reports.
macro_rules! runs_with_unit {
    ($unit:literal) => {
        concat!(
            "select e.id, p.code as place_code, p.name as place_name, e.started_at, e.temperature_celsius, \
             e.duration_seconds::float8 / 3600 as hours, e.notes, e.updated_at, \
             e.ams_spot_id is not null as from_ams, ",
            $unit,
            " as unit, array_agg(des.spool_id) filter (where des.spool_id = any($1)) as requested_spools, \
             array_agg(s.code order by s.number) as codes, array_agg(",
            stored!(),
            " order by s.number) as details \
             from drying_entries e join drying_entry_spools des on des.drying_entry_id = e.id \
             join spools s on s.id = des.spool_id \
             left join places p on p.id = e.place_id \
             where e.id in (select drying_entry_id from drying_entry_spools where spool_id = any($1)) \
             group by e.id, p.code, p.name order by e.started_at desc, e.id",
        )
    };
}

/// Each requested spool's runs, newest first. Each run still names all its spools.
pub async fn runs(
    connection: &mut PgConnection,
    spools: &[Uuid],
    mode: crate::Mode,
) -> Result<HashMap<Uuid, Vec<Run>>, sqlx::Error> {
    let query = match mode {
        crate::Mode::Standalone | crate::Mode::HomeAssistant => runs_with_unit!("null::text"),
        crate::Mode::Bundled => runs_with_unit!(
            "(select r.unit_name from ams_drying_spots ads \
             join ams_drying_runs r on r.id = ads.run_id where ads.id = e.ams_spot_id)"
        ),
    };
    let rows: Vec<RunRow> = sqlx::query_as(query)
        .bind(spools)
        .fetch_all(&mut *connection)
        .await?;
    let mut grouped: HashMap<_, Vec<_>> = HashMap::new();
    for row in rows {
        let run = Run {
            id: row.id,
            place: row
                .place_code
                .zip(row.place_name)
                .map(|(code, name)| RunPlace { code, name }),
            started_at: row.started_at,
            temperature_celsius: row.temperature_celsius,
            hours: row.hours,
            notes: row.notes,
            updated_at: row.updated_at,
            from_ams: row.from_ams,
            unit: row.unit,
            spools: row
                .codes
                .into_iter()
                .zip(row.details)
                .map(|(code, details)| RunSpool {
                    code,
                    color: details.0.entry().map(|entry| entry.color.name),
                })
                .collect(),
        };
        let mut requested = row.requested_spools.into_iter().peekable();
        while let Some(spool) = requested.next() {
            let runs = grouped.entry(spool).or_default();
            if requested.peek().is_none() {
                runs.push(run);
                break;
            }
            runs.push(run.clone());
        }
    }
    Ok(grouped)
}

/// When each dryer last started a run, for its card on Places and its own page.
pub async fn last_dried(pool: &PgPool) -> Result<HashMap<Uuid, DateTime<Utc>>, sqlx::Error> {
    let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "select place_id, max(started_at) from drying_entries \
         where place_id is not null group by place_id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}
