use prism3d_contracts::filament::ledger_v1::LedgerReceipt;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde_json::Value;
use sqlx::{AssertSqlSafe, types::Json};
use uuid::Uuid;

use super::Receipt;
use crate::history::Change;

const RECEIPTS: &str = "filament_ledger_receipts";

pub(super) async fn find(
    tx: &mut Change<'_>,
    operation: Uuid,
) -> sqlx::Result<Option<(Uuid, Value, Json<Receipt>)>> {
    let (sql, args) = Query::select()
        .columns(["principal", "intent", "receipt"])
        .from(RECEIPTS)
        .and_where(Expr::col("operation").eq(operation))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await
}

pub(super) async fn save(
    tx: &mut Change<'_>,
    principal: Uuid,
    operation: Uuid,
    intent: Value,
    receipt: LedgerReceipt,
) -> sqlx::Result<()> {
    let receipt = serde_json::to_value(Receipt::from(receipt))
        .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    let (sql, args) = Query::insert()
        .into_table(RECEIPTS)
        .columns(["operation", "principal", "intent", "receipt"])
        .values([
            Expr::val(operation),
            Expr::val(principal),
            Expr::val(intent),
            Expr::val(receipt),
        ])
        .expect("each ledger receipt column has one value")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
