//! The only data needed from a personal binding to verify a local printer
//! is its hardware digest. Lock the grant before its dependent binding.

use printer_service::database::{Transaction, expressions::lock};
use printer_service::query_tx;
use sea_query::{Expr, ExprTrait, LockType, Query};
use uuid::Uuid;

use super::{ACCOUNTS, Accounts, Action, BINDINGS, STALE, Saved};
use crate::error::{ApiError, ApiResult, internal};

impl Accounts<'_> {
    pub(in crate::prusa) async fn binding_hardware(
        &self,
        tx: &mut Transaction<'_>,
        account: Action,
        printer: Uuid,
    ) -> ApiResult<[u8; 32]> {
        let mut statement = Query::select()
            .columns(Saved::COLUMNS)
            .from(ACCOUNTS)
            .and_where(account.account_scope(self.profile))
            .take();
        lock(&mut statement, tx.engine(), LockType::Share);
        let saved: Option<Saved> = query_tx!(&mut *tx, statement, query_as_with, fetch_optional)
            .map_err(internal("check personal Prusa connection"))?;
        saved.filter(|saved| self.connected(saved)).ok_or(STALE)?;

        let mut statement = Query::select()
            .column("hardware")
            .from(BINDINGS)
            .and_where(account.binding_scope(self.profile))
            .and_where(Expr::col("id").eq(printer))
            .take();
        lock(&mut statement, tx.engine(), LockType::Share);
        let hardware: Option<Vec<u8>> = query_tx!(tx, statement, query_scalar_with, fetch_optional)
            .map_err(internal("check personal Prusa printer"))?
            .ok_or(STALE)?;
        hardware.and_then(|value| value.try_into().ok()).ok_or(ApiError::CodedConflict {
            code: "prusa_cloud_identity_missing",
            reason: "Prusa Connect has not verified a serial number for this printer. Refresh it and try again.",
        })
    }
}
