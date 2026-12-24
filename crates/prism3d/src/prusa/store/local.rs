//! The only data needed from a personal binding to verify a local printer
//! is its hardware digest. Lock the grant before its dependent binding.

use sea_query::{Expr, ExprTrait, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection};
use uuid::Uuid;

use super::{ACCOUNTS, Accounts, Action, BINDINGS, STALE, Saved};
use crate::error::{ApiError, ApiResult, internal};

impl Accounts<'_> {
    pub(in crate::prusa) async fn binding_hardware(
        &self,
        db: &mut PgConnection,
        account: Action,
        printer: Uuid,
    ) -> ApiResult<[u8; 32]> {
        let (sql, args) = Query::select()
            .columns(Saved::COLUMNS)
            .from(ACCOUNTS)
            .and_where(account.account_scope(self.profile))
            .lock(LockType::Share)
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with::<_, Saved, _>(AssertSqlSafe(sql), args)
            .fetch_optional(&mut *db)
            .await
            .map_err(internal("check personal Prusa connection"))?
            .filter(|saved| self.connected(saved))
            .ok_or(STALE)?;

        let (sql, args) = Query::select()
            .column("hardware")
            .from(BINDINGS)
            .and_where(account.binding_scope(self.profile))
            .and_where(Expr::col("id").eq(printer))
            .lock(LockType::Share)
            .build_sqlx(PostgresQueryBuilder);
        let hardware: Option<Vec<u8>> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_optional(db)
            .await
            .map_err(internal("check personal Prusa printer"))?
            .ok_or(STALE)?;
        hardware.and_then(|value| value.try_into().ok()).ok_or(ApiError::CodedConflict {
            code: "prusa_cloud_identity_missing",
            reason: "Prusa Connect has not verified a serial number for this printer. Refresh it and try again.",
        })
    }
}
