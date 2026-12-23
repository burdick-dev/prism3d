//! Drying runs typed by a person (#123 step 5.6; Figma Record drying 160:2684, Edit drying
//! 213:3117, Drying card 143:2387). A run says when, how hot and how long, which spools were in it,
//! and the dryer it was in, or none for somewhere else such as an oven. Recording a run moves no
//! spool, and it is not a change to the spool: the spool's page lists it on its Drying card only.
//! AMS reports and dryer sessions appear alongside them but cannot be edited here.

mod selection;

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
use crate::number::whole;
pub(crate) use selection::in_use;

pub(crate) const SESSION_CONFLICT: &str =
    "This run belongs to a dryer session. Correct the session instead.";

/// The hottest a typed run may be. Filament dryers and ovens used for filament stay below it.
const HOTTEST: i32 = 150;

/// The longest a typed run may be: a week.
const LONGEST_HOURS: f64 = 168.0;

/// How far ahead of the service's clock a start may be, for a phone whose clock runs fast.
const CLOCK_SLACK: TimeDelta = TimeDelta::minutes(5);

/// How hot, how long and when: what Record drying and Edit drying both send.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Timing {
    pub temperature_celsius: i32,
    pub hours: f64,
    pub started_at: DateTime<Utc>,
}

/// Manual runs and assisted targets accept the same temperature and duration.
pub(crate) fn duration_seconds(temperature_celsius: i32, hours: f64) -> Result<i64, Failure> {
    if !(1..=HOTTEST).contains(&temperature_celsius) {
        return Err(Failure::Refused(format!(
            "Type a temperature from 1 to {HOTTEST} °C."
        )));
    }
    if !(hours > 0.0 && hours <= LONGEST_HOURS) {
        return Err(Failure::Refused(format!(
            "Type a duration greater than 0 and up to {LONGEST_HOURS} h."
        )));
    }
    // Whole seconds; at least one, so a very short run is still a run.
    // The checks above keep the seconds well inside an i64.
    Ok(whole::<i64>(hours * 3600.0).map_or(1, |seconds| seconds.max(1)))
}

impl Timing {
    fn seconds(&self) -> Result<i64, Failure> {
        let seconds = duration_seconds(self.temperature_celsius, self.hours)?;
        if self.started_at > Utc::now() + CLOCK_SLACK {
            return Err(Failure::Refused(
                "A drying run can't start in the future.".to_string(),
            ));
        }
        Ok(seconds)
    }
}

#[derive(Debug, PartialEq, Deserialize)]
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
        Some(code) => Some(selection::dryer(&mut change, code).await?),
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
/// them. Only a person's run can be edited here.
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
         updated_at = clock_timestamp() where id = $1 \
         and ams_spot_id is null and automatic_session_id is null",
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
            Some(true) => {
                Failure::Conflict("The AMS recorded this run, so it can't be edited.".to_string())
            }
            Some(false) => Failure::Conflict(SESSION_CONFLICT.to_string()),
            None => Failure::NotFound("No drying run has that id.".to_string()),
        });
    }
    Ok(())
}

/// Targets and measurements describe the whole session, not this spool's share of it.
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
struct Session {
    /// The shared session editor uses this id for both automatic and assisted runs.
    automatic_session_id: Option<Uuid>,
    corrected: bool,
    detected_finish: bool,
    target_temperature_celsius: Option<i32>,
    target_seconds: Option<i64>,
    peak_temperature_celsius: Option<f64>,
    session_peak_watts: Option<f64>,
    session_energy_kwh: Option<f64>,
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
    #[sqlx(flatten)]
    session: Session,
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
    /// Whether an AMS recorded it.
    from_ams: bool,
    /// The AMS as its printer names it, such as "AMS 3H", for a run an AMS recorded.
    unit: Option<String>,
    #[serde(flatten)]
    session: Session,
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
             e.automatic_session_id, coalesce(d.corrected, false) as corrected, \
             d.detected_end is not null as detected_finish, \
             d.target_temperature_celsius, d.target_seconds, d.peak_temperature_celsius, \
             d.peak_watts as session_peak_watts, d.energy_kwh as session_energy_kwh, \
             e.ams_spot_id is not null as from_ams, ",
            $unit,
            " as unit, array_agg(des.spool_id) filter (where des.spool_id = any($1)) as requested_spools, \
             array_agg(s.code order by s.number) as codes, array_agg(",
            stored!(),
            " order by s.number) as details \
             from drying_entries e join drying_entry_spools des on des.drying_entry_id = e.id \
             join spools s on s.id = des.spool_id \
             left join places p on p.id = e.place_id \
             left join dryer_sessions d on d.id = e.automatic_session_id \
             where e.id in (select drying_entry_id from drying_entry_spools where spool_id = any($1)) \
             group by e.id, p.code, p.name, d.id order by e.started_at desc, e.id",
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
            session: row.session,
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
        "select e.place_id, max(coalesce(d.started_at, e.started_at)) from drying_entries e \
         left join dryer_sessions d on d.id = e.automatic_session_id \
         where e.place_id is not null group by e.place_id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

#[test]
fn manual_and_assisted_durations_round_to_positive_seconds_within_the_same_limits() {
    assert_eq!(duration_seconds(1, 0.0001).unwrap(), 1);
    assert_eq!(duration_seconds(150, 168.0).unwrap(), 604_800);
    assert_eq!(duration_seconds(50, 1.0005).unwrap(), 3602);
    for (temperature, hours) in [
        (0, 1.0),
        (151, 1.0),
        (50, 0.0),
        (50, 168.01),
        (50, f64::NAN),
    ] {
        assert!(duration_seconds(temperature, hours).is_err());
    }
}
