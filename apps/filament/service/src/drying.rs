//! Drying runs typed by a person (#123 step 5.6; Figma Record drying 160:2684, Edit drying
//! 213:3117, Drying card 143:2387). A run says when, how hot and how long, which spools were in it,
//! and the dryer it was in, or none for somewhere else such as an oven. Recording a run moves no
//! spool, and it is not a change to the spool: the spool's page lists it on its Drying card only.
//! AMS reports and dryer sessions appear alongside them but cannot be edited here.

use crate::database::{Pool, Transaction};
mod selection;
mod store;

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
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::number::whole;
pub(crate) use selection::in_use;
pub(super) use selection::{code_matches, sqlite_spools};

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
    let id = store::insert(&mut change, place, &form.timing, seconds, notes).await?;
    store::link_spools(&mut change, id, spools).await?;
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
    change: &mut Transaction<'_>,
    id: Uuid,
    timing: &Timing,
    notes: Option<Option<&str>>,
) -> Result<(), Failure> {
    let seconds = timing.seconds()?;
    let notes = notes.map(|notes| notes.map(str::trim).filter(|notes| !notes.is_empty()));
    if !store::correct(change, id, timing, seconds, notes).await? {
        return Err(match store::from_ams(change, id).await? {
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
    requested_spools: sqlx::types::Json<Vec<Uuid>>,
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
    codes: sqlx::types::Json<Vec<String>>,
    details: sqlx::types::Json<Vec<Stored>>,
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

/// Each requested spool's runs, newest first. Each run still names all its spools.
pub async fn runs(
    connection: &mut Transaction<'_>,
    spools: &[Uuid],
    mode: crate::Mode,
) -> Result<HashMap<Uuid, Vec<Run>>, sqlx::Error> {
    let rows = store::runs(connection, spools, mode).await?;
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
                .0
                .into_iter()
                .zip(row.details.0)
                .map(|(code, details)| RunSpool {
                    code,
                    color: details.entry().map(|entry| entry.color.name),
                })
                .collect(),
        };
        let mut requested = row.requested_spools.0.into_iter().peekable();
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
pub async fn last_dried(pool: &Pool) -> Result<HashMap<Uuid, DateTime<Utc>>, sqlx::Error> {
    Ok(store::last_dried(pool).await?.into_iter().collect())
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

#[tokio::test]
async fn sqlite_drying_history_names_every_participant_in_spool_order() {
    let folder = tempfile::tempdir().unwrap();
    let pool = Pool::connect(None, &folder.path().join("filament.sqlite"))
        .await
        .unwrap();
    pool.migrate().await.unwrap();
    let Pool::Sqlite(fixture) = &pool else {
        unreachable!("only a SQLite path was configured");
    };
    let selected = Uuid::from_u128(2);
    for (id, code) in [(Uuid::from_u128(1), "B2222"), (selected, "A2222")] {
        sqlx::query(
            "insert into spools (id, code, starting_weight_grams, remaining_weight_grams, bought_as)
             values (?, ?, 1000, 1000, 'spool')",
        )
        .bind(id)
        .bind(code)
        .execute(fixture)
        .await
        .unwrap();
    }
    let started_at = DateTime::from_timestamp(1_700_000_000, 123_456_000).unwrap();
    let timing = Timing {
        temperature_celsius: 45,
        hours: 0.5,
        started_at,
    };
    let mut tx = pool.begin().await.unwrap();
    let spools = in_use(&mut tx, &["A2222", "B2222"]).await.unwrap();
    let id = store::insert(&mut tx, None, &timing, 1800, None)
        .await
        .unwrap();
    store::link_spools(&mut tx, id, spools).await.unwrap();
    tx.commit().await.unwrap();

    let mut snapshot = pool.read().await.unwrap();
    let history = runs(&mut snapshot, &[selected], crate::Mode::Standalone)
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    let [run] = history[&selected].as_slice() else {
        panic!("the selected spool should have one run");
    };
    assert_eq!(
        (run.id, run.started_at, run.hours),
        (id, started_at, Some(0.5))
    );
    let codes: Vec<_> = run.spools.iter().map(|spool| spool.code.as_str()).collect();
    assert_eq!(codes, ["B2222", "A2222"]);
}
