//! Personal label and camera edits share a single authorization and write.

use std::net::Ipv4Addr;

use sea_query::{Expr, ExprTrait, Func, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Postgres, Transaction};
use uuid::Uuid;

use super::{ACCOUNTS, Accounts, Action, BINDINGS, STALE, Saved, camera, current};
use crate::error::{ApiResult, internal};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::prusa) struct Edit {
    id: Uuid,
    account_id: Uuid,
    revision: Uuid,
    pub name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub location: Option<String>,
    #[serde(default, deserialize_with = "camera::sent")]
    pub buddy_camera: Option<Option<Ipv4Addr>>,
    pub cloud_snapshots: Option<bool>,
}

impl Accounts<'_> {
    pub async fn edit_printer(
        &self,
        mut tx: Transaction<'_, Postgres>,
        edit: Edit,
    ) -> ApiResult<()> {
        // Keep the locally checked grant current through the edit, even
        // if another request is replacing or revoking it.
        let action = Action {
            id: edit.account_id,
            revision: edit.revision,
        };
        let (sql, args) = Query::select()
            .columns(Saved::COLUMNS)
            .from(ACCOUNTS)
            .and_where(action.account_scope(self.profile))
            .lock(LockType::Update)
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with::<_, Saved, _>(AssertSqlSafe(sql), args)
            .fetch_optional(&mut *tx)
            .await
            .map_err(internal("lock personal Prusa connection"))?
            .filter(|account| self.connected(account))
            .ok_or(STALE)?;

        let camera_sent = Expr::val(edit.buddy_camera.is_some());
        let camera = edit.buddy_camera.flatten();
        let (sql, args) = Query::update()
            .table(BINDINGS)
            .value("name", edit.name)
            .value("location", edit.location)
            .value(
                "buddy_camera_ip",
                Expr::case(camera_sent.clone(), camera.map(|ip| ip.to_string()))
                    .finally(Expr::col("buddy_camera_ip")),
            )
            .value(
                "buddy_camera_id",
                Expr::case(camera_sent, camera.map(|_| Uuid::new_v4()))
                    .finally(Expr::col("buddy_camera_id")),
            )
            .value(
                "cloud_snapshots",
                Func::coalesce([
                    Expr::val(edit.cloud_snapshots),
                    Expr::col("cloud_snapshots"),
                ]),
            )
            .and_where(action.binding_scope(self.profile))
            .and_where(Expr::col("id").eq(edit.id))
            .build_sqlx(PostgresQueryBuilder);
        let updated = sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await
            .map_err(internal("edit personal Prusa printer"))?;
        current(updated.rows_affected())?;
        tx.commit()
            .await
            .map_err(internal("commit Prusa printer edit"))
    }
}
