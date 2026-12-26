//! Expire a graph independently of the shared observation and replay journal.

use chrono::DateTime;
use prism3d_contracts::observations::measurements_v1::{BindingScope, Resource};
use sea_query::{Expr, ExprTrait, InsertStatement, OnConflict, Query};
use uuid::Uuid;

use super::{Failure, Mode, RETENTION, Store, Transaction, capability, write::Error};
use crate::{GraphBinding, GraphExpiry};

fn key(binding: GraphBinding) -> [(&'static str, Expr); 8] {
    let (kind, id) = match binding.resource {
        Resource::Machine(id) => ("machine", Uuid::from(id)),
        Resource::Place(id) => ("place", Uuid::from(id)),
    };
    let series = binding.series;
    [
        ("resource_kind", Expr::val(kind)),
        ("resource_id", Expr::val(id)),
        ("revision", Expr::val(Uuid::from(binding.revision))),
        ("source", Expr::val(Uuid::from(series.source))),
        ("generation", Expr::val(Uuid::from(series.generation))),
        ("device", Expr::val(Uuid::from(series.device))),
        ("capability", Expr::val(capability(series.capability))),
        ("channel", Expr::val(Uuid::from(series.channel))),
    ]
}

const BOUNDARY: [&str; 2] = ["keep_seconds", "keep_nanos"];

fn advance(binding: GraphBinding, expiry: GraphExpiry) -> InsertStatement {
    let fields = key(binding);
    let columns = fields.iter().map(|(name, _)| *name);
    // Compare both parts under the upsert lock, not in a preceding read.
    // Nothing, including an older maintenance pass, can reopen a cleared graph.
    let time = |table: &'static str| Expr::tuple(BOUNDARY.map(|col| Expr::col((table, col))));
    let mut conflict = OnConflict::columns(columns.clone());
    conflict
        .update_columns(BOUNDARY)
        .action_and_where(Expr::col((RETENTION, "keep_seconds")).is_not_null());
    let boundary = match expiry {
        GraphExpiry::Before(at) => {
            conflict.action_and_where(time(RETENTION).lt(time("excluded")));
            [
                Expr::val(at.timestamp()),
                Expr::val(i64::from(at.timestamp_subsec_nanos())),
            ]
        }
        GraphExpiry::Clear => [Expr::val(None::<i64>), Expr::val(None::<i32>)],
    };
    let mut insert = Query::insert();
    insert
        .into_table(RETENTION)
        .columns(columns.chain(BOUNDARY));
    insert
        .values_panic(fields.into_iter().map(|(_, value)| value).chain(boundary))
        .on_conflict(conflict)
        .take()
}

impl Store {
    pub(crate) async fn expire_graph(
        &self,
        binding: GraphBinding,
        expiry: GraphExpiry,
    ) -> Result<bool, Error> {
        let statement = advance(binding, expiry);
        with_backend!(self.begin(Mode::Write).await?, |mut tx, builder| {
            let changed = execute!(tx, builder, statement);
            tx.commit().await?;
            Ok(changed == 1)
        })
    }
}

/// Narrow an already authorized graph read in the same snapshot as its data.
/// `None` means the entire binding has been cleared, not an absent policy.
pub(super) async fn retained(
    tx: &mut Transaction,
    mut scope: BindingScope,
) -> Result<Option<BindingScope>, Failure> {
    let mut query = Query::select();
    query.columns(BOUNDARY).from(RETENTION);
    for (name, value) in key(scope.into()) {
        query.and_where(Expr::col(name).eq(value));
    }
    let row: Option<(Option<i64>, Option<i32>)> = with_backend!(tx, |conn, builder| {
        fetch!(*conn, builder, query, fetch_optional)
    });
    match row {
        None => Ok(Some(scope)),
        Some((None, None)) => Ok(None),
        Some((seconds, nanos)) => {
            let cutoff = seconds
                .zip(nanos)
                .and_then(|(s, n)| DateTime::from_timestamp(s, n.try_into().ok()?))
                .ok_or_else(|| sqlx::Error::Decode("invalid graph retention boundary".into()))?;
            scope.from = std::cmp::max(scope.from, cutoff);
            Ok(Some(scope))
        }
    }
}
