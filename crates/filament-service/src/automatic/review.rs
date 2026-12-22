//! A correction replaces the inventory projection, never the detector's
//! boundaries or measured values. Reviewing does not move any spools.

use std::collections::HashMap;

use chrono::Utc;
use filament::spool_code::SpoolCode;
use serde::Deserialize;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{Span, Time, Visit, history};
use crate::{Failure, places};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Correction {
    pub revision: Uuid,
    started_at: Time,
    ended_at: Time,
    spools: Vec<Visit>,
}

impl Correction {
    fn validate(&mut self) -> Result<(), Failure> {
        // Postgres stores microseconds. A smaller gap would collapse to a
        // zero-length interval when saved.
        if self.started_at.timestamp_micros() >= self.ended_at.timestamp_micros()
            || self.ended_at > Utc::now()
        {
            return Err(Failure::Refused(
                "Choose a finish after the start and not in the future.".into(),
            ));
        }
        if self.spools.is_empty() {
            return Err(Failure::Refused("Pick at least one spool.".into()));
        }
        self.spools.sort_by_key(|v| v.started_at);
        let mut last = HashMap::new();
        for visit in &mut self.spools {
            visit.code = SpoolCode::from(visit.code.as_str()).to_string();
            let Some(end) = visit.ended_at.filter(|end| {
                visit.started_at >= self.started_at
                    && end.timestamp_micros() > visit.started_at.timestamp_micros()
                    && *end <= self.ended_at
            }) else {
                return Err(Failure::Refused(
                    "Keep each spool's time within the session.".into(),
                ));
            };
            if last
                .insert(&visit.code, end)
                .is_some_and(|until| until > visit.started_at)
            {
                return Err(Failure::Refused(
                    "The same spool's times cannot overlap.".into(),
                ));
            }
        }
        Ok(())
    }

    async fn spans(&self, db: &mut PgConnection) -> Result<Vec<Span>, Failure> {
        let codes: Vec<_> = self.spools.iter().map(|v| v.code.as_str()).collect();
        // A spool used up since the drying run can still have its history corrected.
        let spools: HashMap<String, Uuid> = sqlx::query_as(
            "select code, id from spools where code = any($1) and not on_order order by id for share",
        )
        .bind(codes)
        .fetch_all(db)
        .await?
        .into_iter()
        .collect();
        self.spools
            .iter()
            .map(|visit| {
                let spool_id = spools.get(&visit.code).ok_or_else(|| {
                    Failure::NotFound(format!("No received spool has the code {}.", visit.code))
                })?;
                Ok(Span {
                    spool_id: *spool_id,
                    started_at: visit.started_at,
                    ended_at: visit.ended_at.expect("validated visit"),
                })
            })
            .collect()
    }
}

pub(super) async fn apply(
    pool: &PgPool,
    code: &str,
    id: Uuid,
    revision: Uuid,
    edit: Option<Correction>,
) -> Result<(), Failure> {
    let mut tx = pool.begin().await?;
    let place = places::known(&mut *tx, code).await?;
    let current: Option<Uuid> = sqlx::query_scalar(
        "select revision from dryer_sessions where id = $1 and place_id = $2 and not active for update",
    )
    .bind(id)
    .bind(place)
    .fetch_optional(&mut *tx)
    .await?;
    if current != Some(revision) {
        return Err(Failure::Conflict(
            "This session is still running or has changed. Reload the dryer.".into(),
        ));
    }
    if let Some(mut edit) = edit {
        edit.validate()?;
        let spans = edit.spans(&mut tx).await?;
        sqlx::query(
            "update dryer_sessions set started_at = $2, ended_at = $3, corrected = true,
             revision = gen_random_uuid(), reason = null, suggestions = '[]' where id = $1",
        )
        .bind(id)
        .bind(edit.started_at)
        .bind(edit.ended_at)
        .execute(&mut *tx)
        .await?;
        history::replace(&mut tx, id, place, &spans).await?;
    } else {
        sqlx::query("delete from dryer_sessions where id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}
