use crate::database::query_pool;
use std::{future::Future, num::NonZeroU64, pin::Pin};

use chrono::{DateTime, TimeDelta, Utc};
use prism3d_contracts::{
    filament::drying_v1::{
        Conditions, DryingReadError, DryingReader, DryingResult, DryingResultId, DryingSource,
        DryingSubject, Participation, ParticipationEnd, ReviewReason,
    },
    host::identity_v1::{AdmissionTarget, Caller},
    machines::materials_v1::CelsiusSetPoint,
    observations::measurements_v1::Finite,
};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use uuid::Uuid;

use super::Owner;

impl DryingReader for Owner {
    fn result<'a>(
        &'a self,
        caller: &'a Caller,
        subject: DryingSubject,
        id: DryingResultId,
    ) -> Pin<Box<dyn Future<Output = Result<Option<DryingResult>, DryingReadError>> + Send + 'a>>
    {
        Box::pin(async move {
            self.identity
                .admit(caller, AdmissionTarget::Inventory)
                .await?;
            match (subject, id) {
                (subject, DryingResultId::Entry(entry)) => self.entry(subject, entry.into()).await,
                (DryingSubject::Place(place), DryingResultId::SessionReview(session)) => {
                    self.session_review(place.into(), session.into()).await
                }
                (DryingSubject::Spool(_), DryingResultId::SessionReview(_)) => Ok(None),
            }
        })
    }
}

impl Owner {
    async fn entry(
        &self,
        subject: DryingSubject,
        id: Uuid,
    ) -> Result<Option<DryingResult>, DryingReadError> {
        let subject_match = match subject {
            DryingSubject::Spool(spool) => Expr::exists(
                participants()
                    .and_where(Expr::col("spool_id").eq(Uuid::from(spool)))
                    .take(),
            ),
            DryingSubject::Place(place) => Expr::col(("e", "place_id")).eq(Uuid::from(place)),
        };
        let row: Option<Entry> = query_pool!(
            &self.pool,
            Query::select()
                .columns(
                    [
                        "id",
                        "result_revision",
                        "place_id",
                        "started_at",
                        "duration_seconds",
                        "temperature_celsius",
                        "ams_spot_id",
                        "ams_source",
                        "ams_run",
                        "ams_revision",
                        "ams_ended_at",
                        "ams_uncertain_after",
                        "automatic_session_id",
                        "automatic_end",
                    ]
                    .map(|column| ("e", column)),
                )
                .columns(
                    [
                        "target_temperature_celsius",
                        "target_seconds",
                        "peak_temperature_celsius",
                        "peak_watts",
                        "energy_kwh",
                    ]
                    .map(|column| ("d", column)),
                )
                .expr_as(Expr::col(("d", "revision")), "session_revision")
                .expr_as(Expr::not_exists(participants()), "unassigned")
                .from_as("drying_entries", "e")
                .join_as(
                    JoinType::LeftJoin,
                    "dryer_sessions",
                    "d",
                    Expr::col(("d", "id")).equals(("e", "automatic_session_id")),
                )
                .and_where(Expr::col(("e", "id")).eq(id))
                .and_where(subject_match),
            query_as_with,
            fetch_optional
        )
        .map_err(unavailable)?;
        row.map(Entry::result).transpose()
    }

    async fn session_review(
        &self,
        place: Uuid,
        id: Uuid,
    ) -> Result<Option<DryingResult>, DryingReadError> {
        let row: Option<SessionReview> = query_pool!(
            &self.pool,
            Query::select()
                .columns([
                    "id",
                    "revision",
                    "place_id",
                    "started_at",
                    "ended_at",
                    "last_reading",
                    "target_temperature_celsius",
                    "target_seconds",
                    "peak_temperature_celsius",
                    "peak_watts",
                    "energy_kwh",
                    "reason",
                ])
                .from("dryer_sessions")
                .and_where(Expr::col("id").eq(id))
                .and_where(Expr::col("place_id").eq(place))
                .and_where(Expr::col("reason").is_not_null()),
            query_as_with,
            fetch_optional
        )
        .map_err(unavailable)?;
        row.map(SessionReview::result).transpose()
    }
}

fn participants() -> SelectStatement {
    Query::select()
        .expr(Expr::cust("1"))
        .from("drying_entry_spools")
        .and_where(Expr::col("drying_entry_id").equals(("e", "id")))
        .take()
}

#[derive(sqlx::FromRow)]
struct Entry {
    id: Uuid,
    result_revision: Uuid,
    place_id: Option<Uuid>,
    started_at: DateTime<Utc>,
    duration_seconds: Option<i64>,
    temperature_celsius: Option<i32>,
    ams_spot_id: Option<Uuid>,
    ams_source: Option<Uuid>,
    ams_run: Option<Uuid>,
    #[sqlx(try_from = "crate::database::Stored<Option<Decimal>>")]
    ams_revision: Option<Decimal>,
    ams_ended_at: Option<DateTime<Utc>>,
    ams_uncertain_after: Option<DateTime<Utc>>,
    automatic_session_id: Option<Uuid>,
    automatic_end: Option<DateTime<Utc>>,
    session_revision: Option<Uuid>,
    target_temperature_celsius: Option<i32>,
    target_seconds: Option<i64>,
    peak_temperature_celsius: Option<f64>,
    peak_watts: Option<f64>,
    energy_kwh: Option<f64>,
    unassigned: bool,
}

impl Entry {
    fn result(self) -> Result<DryingResult, DryingReadError> {
        let source = self.source()?;
        let ams = matches!(source, DryingSource::Ams { .. });
        let end = if let Some(at) = self.ams_uncertain_after {
            ParticipationEnd::InterruptedAfter(at)
        } else if let Some(at) = self.ams_ended_at.or(self.automatic_end) {
            ParticipationEnd::CompletedAt(at)
        } else if let Some(seconds) = self.duration_seconds {
            ParticipationEnd::CompletedAt(
                self.started_at
                    .checked_add_signed(
                        TimeDelta::try_seconds(seconds).ok_or(DryingReadError::Unavailable)?,
                    )
                    .ok_or(DryingReadError::Unavailable)?,
            )
        } else {
            ParticipationEnd::Ongoing
        };
        let temperature = degrees(self.temperature_celsius);
        let review = if self.ams_uncertain_after.is_some() {
            Some(ReviewReason::Interrupted)
        } else if self.unassigned {
            Some(ReviewReason::Unassigned)
        } else {
            None
        };
        Ok(DryingResult {
            id: DryingResultId::Entry(self.id.into()),
            // A session edit and a visit edit both invalidate the displayed result.
            revision: combined_revision(self.result_revision, self.session_revision).into(),
            place: self.place_id.map(Into::into),
            source,
            participation: Participation {
                started_at: self.started_at,
                end,
            },
            conditions: Conditions {
                target_celsius: if ams {
                    temperature
                } else {
                    degrees(self.target_temperature_celsius)
                },
                target_seconds: positive(self.target_seconds),
                manual_celsius: if ams { None } else { temperature },
                measured_peak_celsius: finite(self.peak_temperature_celsius),
                measured_peak_watts: finite(self.peak_watts),
                measured_energy_kwh: finite(self.energy_kwh),
            },
            review,
        })
    }

    fn source(&self) -> Result<DryingSource, DryingReadError> {
        if let Some(spot) = self.ams_spot_id {
            let revision = self
                .ams_revision
                .and_then(|revision| revision.to_u64())
                .and_then(NonZeroU64::new)
                .ok_or(DryingReadError::Unavailable)?;
            return match (self.ams_source, self.ams_run) {
                (Some(source), Some(run)) => Ok(DryingSource::Ams {
                    source: source.into(),
                    run: run.into(),
                    interval: spot.into(),
                    revision,
                }),
                _ => Err(DryingReadError::Unavailable),
            };
        }
        Ok(self
            .automatic_session_id
            .map_or(DryingSource::Manual, |session| {
                if self.target_seconds.is_some() {
                    DryingSource::Assisted(session.into())
                } else {
                    DryingSource::Automatic(session.into())
                }
            }))
    }
}

#[derive(sqlx::FromRow)]
struct SessionReview {
    id: Uuid,
    revision: Uuid,
    place_id: Uuid,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    last_reading: Option<DateTime<Utc>>,
    target_temperature_celsius: Option<i32>,
    target_seconds: Option<i64>,
    peak_temperature_celsius: Option<f64>,
    peak_watts: Option<f64>,
    energy_kwh: Option<f64>,
    reason: String,
}

impl SessionReview {
    fn result(self) -> Result<DryingResult, DryingReadError> {
        let (end, review) = match self.reason.as_str() {
            "interrupted" => (
                ParticipationEnd::InterruptedAfter(
                    self.last_reading.ok_or(DryingReadError::Unavailable)?,
                ),
                ReviewReason::Interrupted,
            ),
            "unassigned" => (
                ParticipationEnd::CompletedAt(self.ended_at.ok_or(DryingReadError::Unavailable)?),
                ReviewReason::Unassigned,
            ),
            _ => return Err(DryingReadError::Unavailable),
        };
        let session = self.id.into();
        Ok(DryingResult {
            id: DryingResultId::SessionReview(session),
            revision: self.revision.into(),
            source: if self.target_seconds.is_some() {
                DryingSource::Assisted(session)
            } else {
                DryingSource::Automatic(session)
            },
            place: Some(self.place_id.into()),
            participation: Participation {
                started_at: self.started_at,
                end,
            },
            conditions: Conditions {
                target_celsius: degrees(self.target_temperature_celsius),
                target_seconds: positive(self.target_seconds),
                manual_celsius: None,
                measured_peak_celsius: finite(self.peak_temperature_celsius),
                measured_peak_watts: finite(self.peak_watts),
                measured_energy_kwh: finite(self.energy_kwh),
            },
            review: Some(review),
        })
    }
}

fn combined_revision(entry: Uuid, session: Option<Uuid>) -> Uuid {
    session.map_or(entry, |session| {
        Uuid::from_u128(entry.as_u128() ^ session.as_u128())
    })
}

fn degrees(value: Option<i32>) -> Option<CelsiusSetPoint> {
    value
        .and_then(|value| u32::try_from(value).ok())
        .and_then(|value| value.try_into().ok())
}

fn positive(value: Option<i64>) -> Option<NonZeroU64> {
    value
        .and_then(|value| u64::try_from(value).ok())
        .and_then(NonZeroU64::new)
}

fn finite(value: Option<f64>) -> Option<Finite> {
    value.and_then(Finite::new)
}

fn unavailable(error: sqlx::Error) -> DryingReadError {
    tracing::warn!(%error, "Filament could not read drying result");
    DryingReadError::Unavailable
}
