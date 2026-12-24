use crate::database::query_tx;
use prism3d_contracts::filament::ledger_v1::LedgerReceipt;
use sea_query::{Expr, ExprTrait, Query};
use serde_json::Value;
use sqlx::types::Json;
use uuid::Uuid;

use super::Receipt;
use crate::history::Change;

const RECEIPTS: &str = "filament_ledger_receipts";

pub(super) async fn find(
    tx: &mut Change<'_>,
    operation: Uuid,
) -> sqlx::Result<Option<(Uuid, Value, Json<Receipt>)>> {
    query_tx!(
        &mut *tx,
        Query::select()
            .columns(["principal", "intent", "receipt"])
            .from(RECEIPTS)
            .and_where(Expr::col("operation").eq(operation)),
        query_as_with,
        fetch_optional
    )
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
    query_tx!(
        &mut *tx,
        Query::insert()
            .into_table(RECEIPTS)
            .columns(["operation", "principal", "intent", "receipt"])
            .values([
                Expr::val(operation),
                Expr::val(principal),
                Expr::val(intent),
                Expr::val(receipt),
            ])
            .expect("each ledger receipt column has one value"),
        query_with,
        execute
    )?;
    Ok(())
}
