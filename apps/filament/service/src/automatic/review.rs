//! A correction replaces the inventory projection, never the detector's
//! boundaries or measured values. Reviewing does not move any spools.

use crate::database::{Pool, Transaction, query_tx};
use std::collections::HashMap;

use chrono::Utc;
use filament::spool_code::SpoolCode;
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use serde::Deserialize;
use uuid::Uuid;

use super::{Span, Time, Visit, history};
use crate::{Failure, drying, places};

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
        // Both databases store microseconds. A smaller gap would collapse to a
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

    async fn spans(&self, db: &mut Transaction<'_>) -> Result<Vec<Span>, Failure> {
        let codes: Vec<_> = self.spools.iter().map(|v| v.code.as_str()).collect();
        let engine = db.engine();
        // A spool used up since the drying run can still have its history corrected.
        let spools: HashMap<String, Uuid> = query_tx!(
            db,
            Query::select()
                .columns(["code", "id"])
                .from("spools")
                .and_where(drying::code_matches(engine, Expr::col("code"), &codes))
                .and_where(Expr::col("on_order").not())
                .order_by("id", Order::Asc)
                .lock(LockType::Share),
            query_as_with,
            fetch_all
        )?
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
    pool: &Pool,
    code: &str,
    id: Uuid,
    revision: Uuid,
    edit: Option<Correction>,
) -> Result<(), Failure> {
    let mut tx = pool.begin().await?;
    let place = places::known(&mut tx, code).await?;
    let current: Option<Uuid> = query_tx!(
        &mut tx,
        Query::select()
            .column("revision")
            .from("dryer_sessions")
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("place_id").eq(place))
            .and_where(Expr::col("active").not())
            .lock(LockType::Update),
        query_scalar_with,
        fetch_optional
    )?;
    if current != Some(revision) {
        return Err(Failure::Conflict(
            "This session is still running or has changed. Reload the dryer.".into(),
        ));
    }
    if let Some(mut edit) = edit {
        edit.validate()?;
        let spans = edit.spans(&mut tx).await?;
        let revision = Uuid::new_v4();
        query_tx!(
            &mut tx,
            Query::update()
                .table("dryer_sessions")
                .value("started_at", edit.started_at)
                .value("ended_at", edit.ended_at)
                .value("corrected", true)
                .value("revision", revision)
                .value("reason", None::<&str>)
                .value("suggestions", serde_json::Value::Array(Vec::new()))
                .and_where(Expr::col("id").eq(id)),
            query_with,
            execute
        )?;
        history::replace(&mut tx, id, place, &spans).await?;
    } else {
        query_tx!(
            &mut tx,
            Query::delete()
                .from_table("dryer_sessions")
                .and_where(Expr::col("id").eq(id)),
            query_with,
            execute
        )?;
    }
    tx.commit().await?;
    Ok(())
}
