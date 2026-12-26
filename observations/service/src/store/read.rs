use std::num::NonZeroU32;

use chrono::{DateTime, Utc};
use prism3d_contracts::observations::measurements_v1::{
    BindingScope, CommittedInput, Cursor, HistorySlice, Observation, ReadError, ReplayError,
    ReplayPage, ReplayWindow, SourceGeneration, SourceId, TimeRange, VERSION,
};
use prism3d_contracts::snapshots_v1::History;
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use uuid::Uuid;

use super::{
    Journal, SAMPLES, SOURCES, Store,
    record::{EVIDENCE, Record},
    series_row,
};

fn at(time: DateTime<Utc>) -> Expr {
    Expr::tuple([
        Expr::val(time.timestamp()),
        Expr::val(i64::from(time.timestamp_subsec_nanos())),
    ])
}

fn scoped(scope: BindingScope) -> SelectStatement {
    let timestamp = || Expr::tuple([Expr::col("observed_seconds"), Expr::col("nanos")]);
    let mut rows = Query::select();
    rows.from(SAMPLES)
        .and_where(Expr::col("series_id").in_subquery(series_row(scope.series).column("id").take()))
        .and_where(timestamp().gte(at(scope.from)));
    if let Some(end) = scope.until {
        rows.and_where(timestamp().lt(at(end)));
    }
    rows
}

fn unavailable(error: sqlx::Error) -> ReadError {
    tracing::warn!(%error, "Observations read failed");
    ReadError::Unavailable
}

fn ordered(scope: BindingScope, order: Order, limit: u64) -> SelectStatement {
    scoped(scope)
        .order_by("observed_seconds", order.clone())
        .order_by("nanos", order.clone())
        .order_by("position", order)
        .limit(limit)
        .take()
}

impl Store {
    async fn registration(&self, source: SourceId) -> sqlx::Result<Option<(Uuid,)>> {
        let query = Query::select()
            .column("generation")
            .from(SOURCES)
            .and_where(Expr::col("source").eq(Uuid::from(source)))
            .and_where(Expr::col("active").eq(true))
            .take();
        with_pool!(self, |pool, builder| {
            let mut conn = pool.acquire().await?;
            Ok(fetch!(conn, builder, query, fetch_optional))
        })
    }

    pub(crate) async fn active_generation(
        &self,
        source: SourceId,
    ) -> Result<Option<SourceGeneration>, ReadError> {
        let active = self.registration(source).await.map_err(unavailable)?;
        Ok(active.map(|(generation,)| generation.into()))
    }

    fn read_snapshot(&self) -> &'static str {
        match self {
            Store::Postgres(_) => "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
            Store::Sqlite(_) => "BEGIN",
        }
    }

    async fn last(&self, scope: BindingScope) -> sqlx::Result<Option<Record>> {
        let query = ordered(scope, Order::Desc, 1).columns(EVIDENCE).take();
        with_pool!(self, |pool, builder| {
            let mut conn = pool.acquire().await?;
            Ok(fetch!(conn, builder, query, fetch_optional))
        })
    }

    pub(crate) async fn latest(
        &self,
        scope: BindingScope,
    ) -> Result<Option<Observation>, ReadError> {
        self.last(scope)
            .await
            .map_err(unavailable)?
            .map(|row| row.decode(scope.series).ok_or(ReadError::Unavailable))
            .transpose()
    }

    async fn graph(
        &self,
        scope: BindingScope,
        range: TimeRange,
        limit: u64,
    ) -> sqlx::Result<(bool, Vec<Record>)> {
        // A range can start during an outage. Look back only within this
        // binding, in the same snapshot, and never return the predecessor.
        let before = BindingScope {
            until: Some(range.start()),
            ..scope
        };
        let within = BindingScope {
            from: range.start(),
            until: Some(range.end()),
            ..scope
        };
        let prior = ordered(before, Order::Desc, 1).column("quality").take();
        let query = ordered(within, Order::Asc, limit).columns(EVIDENCE).take();
        with_pool!(self, |pool, builder| {
            let mut tx = pool.begin_with(self.read_snapshot()).await?;
            let state: Option<(String,)> = fetch!(tx, builder, prior, fetch_optional);
            let rows = fetch!(tx, builder, query, fetch_all);
            tx.commit().await?;
            Ok((state.is_some_and(|(q,)| q == "unavailable"), rows))
        })
    }

    pub(crate) async fn range(
        &self,
        scope: BindingScope,
        range: TimeRange,
        budget: NonZeroU32,
    ) -> Result<HistorySlice, ReadError> {
        let (down, records) = self
            .graph(scope, range, u64::from(budget.get()) + 1)
            .await
            .map_err(unavailable)?;
        let rows = records
            .into_iter()
            .map(|r| r.decode(scope.series).ok_or(ReadError::Unavailable))
            .collect::<Result<_, _>>()?;
        crate::history::project(rows, range, budget, down)
    }

    // The immutable journal retains receipts even after replay expiry. Verify
    // the internal sequence before projecting positions visible to this grant.
    async fn page(
        &self,
        scope: BindingScope,
        offset: u64,
        limit: u64,
    ) -> sqlx::Result<Option<(i64, i64, Vec<Record>)>> {
        with_pool!(self, |pool, builder| {
            let mut tx = pool.begin_with(self.read_snapshot()).await?;
            let counts: Journal = fetch!(tx, builder, super::totals(scope.series), fetch_one);
            if !counts.complete_through(counts.tail) {
                return Ok(None);
            }
            let visible = scoped(scope)
                .expr(Expr::col("position").count())
                .expr(
                    Expr::case(Expr::col("position").lte(counts.floor), 1)
                        .finally(Option::<i32>::None)
                        .count(),
                )
                .take();
            let (tail, floor) = fetch!(tx, builder, visible, fetch_one);
            let page = scoped(scope)
                .columns(EVIDENCE)
                .order_by("position", Order::Asc)
                .offset(offset)
                .limit(limit)
                .take();
            let rows = fetch!(tx, builder, page, fetch_all);
            tx.commit().await?;
            Ok(Some((tail, floor, rows)))
        })
    }

    pub(crate) async fn replay(
        &self,
        scope: BindingScope,
        history: History,
        after: Option<Cursor>,
        limit: NonZeroU32,
    ) -> Result<ReplayPage, ReplayError> {
        let mut window = ReplayWindow {
            scope,
            history: Uuid::from(history.installation).into(),
            timeline: Uuid::from(history.timeline).into(),
            floor: 0,
            tail: u64::MAX,
        };
        let start = window.resume_after(after)?;
        if start > i64::MAX.unsigned_abs() {
            return Err(ReplayError::Ahead);
        }
        let (tail, floor, rows) = self
            .page(scope, start, limit.get().into())
            .await
            .map_err(unavailable)?
            .ok_or(ReplayError::Gap)?;
        window.tail = tail.unsigned_abs();
        window.floor = floor.unsigned_abs();
        window.resume_after(after)?;
        let mut inputs = Vec::with_capacity(rows.len());
        for (position, row) in (start + 1..).zip(rows) {
            inputs.push(CommittedInput {
                position,
                version: VERSION,
                observation: row.decode(scope.series).ok_or(ReplayError::Gap)?,
            });
        }
        ReplayPage::checked(scope, window, after, limit, inputs)
    }
}
