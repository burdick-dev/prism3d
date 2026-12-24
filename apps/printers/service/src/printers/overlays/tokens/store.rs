//! Persist only the digest. A replaced connection counts as revoked even
//! when nobody explicitly revoked the token.
use sea_query::{
    Expr, ExprTrait, JoinType, LockType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::{Create, Grant, Summary};
use crate::postgres::{epoch, hours_from_now, overlay_revision};

const TOKENS: &str = "overlay_tokens";
const PRINTERS: &str = "printers";

pub(super) async fn insert(
    db: &mut PgConnection,
    id: Uuid,
    input: &Create,
    video_revision: Option<Uuid>,
    hash: &[u8],
    video_key: Option<&[u8]>,
) -> sqlx::Result<bool> {
    let source = Query::select()
        .expr(Expr::val(id))
        .columns(["id", "connection_revision"])
        .expr(Expr::val(hash.to_vec()))
        .expr(Expr::val(input.label.trim()))
        .expr(Expr::val(input.fields.clone()))
        .expr(Expr::val(video_key.map(<[u8]>::to_vec)))
        .expr(hours_from_now(input.lifetime_hours))
        .expr(Expr::val(video_revision.filter(|_| input.video)))
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(input.printer_id))
        .and_where(Expr::col("address").is_not_null())
        .and_where(overlay_revision().eq(input.revision.to_vec()))
        .lock(LockType::Share)
        .take();
    let (sql, args) = Query::insert()
        .into_table(TOKENS)
        .columns([
            "id",
            "printer_id",
            "connection_revision",
            "token_hash",
            "label",
            "fields",
            "video_key",
            "expires_at",
            "video_revision",
        ])
        .select_from(source)
        .expect("each overlay token column has a selected expression")
        .build_sqlx(PostgresQueryBuilder);
    let saved = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(saved.rows_affected() != 0)
}

fn tokens() -> SelectStatement {
    Query::select()
        .columns([(TOKENS, "id"), (TOKENS, "printer_id"), (TOKENS, "fields")])
        .expr_as(epoch(Expr::col((TOKENS, "expires_at"))), "expires_at")
        .from(TOKENS)
        .join(
            JoinType::InnerJoin,
            PRINTERS,
            Expr::col((PRINTERS, "id")).eq(Expr::col((TOKENS, "printer_id"))),
        )
        .and_where(Expr::col((PRINTERS, "address")).is_not_null())
        .take()
}

fn current_video() -> Expr {
    let revision = Expr::col((TOKENS, "video_revision"));
    revision.clone().is_null().or(revision.is_in([
        Expr::col((PRINTERS, "camera_revision")),
        Expr::col((PRINTERS, "still_revision")),
    ]))
}

pub(super) async fn list(pool: &PgPool) -> sqlx::Result<Vec<Summary>> {
    let revoked = Expr::col((TOKENS, "revoked"))
        .or(Expr::col((TOKENS, "connection_revision"))
            .ne(Expr::col((PRINTERS, "connection_revision"))))
        .or(current_video().not());
    let (sql, args) = tokens()
        .column((TOKENS, "label"))
        .expr_as(Expr::col((TOKENS, "video_key")).is_not_null(), "video")
        .expr_as(revoked, "revoked")
        .order_by((TOKENS, "created_at"), Order::Desc)
        .order_by((TOKENS, "id"), Order::Desc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

pub(super) async fn lookup(pool: &PgPool, hash: &[u8]) -> sqlx::Result<Option<Grant>> {
    let (sql, args) = tokens()
        .column((TOKENS, "video_key"))
        .and_where(Expr::col((TOKENS, "token_hash")).eq(hash.to_vec()))
        .and_where(Expr::col((TOKENS, "revoked")).not())
        .and_where(Expr::col((TOKENS, "expires_at")).gt(Expr::current_timestamp()))
        .and_where(
            Expr::col((TOKENS, "connection_revision"))
                .eq(Expr::col((PRINTERS, "connection_revision"))),
        )
        .and_where(current_video())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(super) async fn revoke(db: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    let (sql, args) = Query::update()
        .table(TOKENS)
        .value("revoked", true)
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(result.rows_affected() != 0)
}
