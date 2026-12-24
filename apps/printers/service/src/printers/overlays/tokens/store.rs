//! Persist only the digest. A replaced connection counts as revoked even
//! when nobody explicitly revoked the token.
use chrono::TimeDelta;
use sea_query::{Expr, ExprTrait, Func, JoinType, LockType, Order, Query, SelectStatement};
use uuid::Uuid;

use super::{Create, Grant, Summary};
use crate::database::{
    Engine, Pool, Transaction,
    expressions::{epoch, lock},
    now, query_pool, query_tx,
};
use crate::postgres::{hours_from_now, json};

const TOKENS: &str = "overlay_tokens";
const PRINTERS: &str = "printers";
const REVISION_COLUMNS: [&str; 4] = [
    "connection_revision",
    "camera_revision",
    "still_revision",
    "webcam_revision",
];

fn expires_at(db: &Transaction<'_>, hours: i32) -> Expr {
    match db {
        Transaction::Postgres(_) => hours_from_now(hours),
        Transaction::Sqlite(_, started) => Expr::val(*started + TimeDelta::hours(i64::from(hours))),
    }
}

fn fields_value(engine: Engine, fields: &[String]) -> sqlx::Result<Expr> {
    Ok(match engine {
        Engine::Postgres => Expr::val(fields.to_vec()),
        Engine::Sqlite => Expr::val(json(fields)?),
    })
}

pub(super) async fn insert(
    db: &mut Transaction<'_>,
    id: Uuid,
    input: &Create,
    video_revision: Option<Uuid>,
    hash: &[u8],
    video_key: Option<&[u8]>,
) -> sqlx::Result<bool> {
    let mut source = Query::select();
    source
        .expr(Expr::val(id))
        .columns(["id", "connection_revision"])
        .expr(Expr::val(hash.to_vec()))
        .expr(Expr::val(input.label.trim()))
        .expr(fields_value(db.engine(), &input.fields)?)
        .expr(Expr::val(video_key.map(<[u8]>::to_vec)))
        .expr(db.now())
        .expr(expires_at(db, input.lifetime_hours))
        .expr(Expr::val(video_revision.filter(|_| input.video)))
        .from(PRINTERS)
        .and_where(Expr::col("id").eq(input.printer_id))
        .and_where(Expr::col("address").is_not_null());
    for (column, revision) in REVISION_COLUMNS.into_iter().zip(input.revision) {
        source.and_where(Expr::col(column).eq(revision));
    }
    lock(&mut source, db.engine(), LockType::Share);
    let query = Query::insert()
        .into_table(TOKENS)
        .columns([
            "id",
            "printer_id",
            "connection_revision",
            "token_hash",
            "label",
            "fields",
            "video_key",
            "created_at",
            "expires_at",
            "video_revision",
        ])
        .select_from(source)
        .expect("each overlay token column has a selected expression")
        .take();
    let saved = query_tx!(db, query, query_with, execute)?;
    Ok(saved.rows_affected() != 0)
}

fn tokens(engine: Engine) -> SelectStatement {
    let fields = Expr::col((TOKENS, "fields"));
    let fields = match engine {
        Engine::Postgres => Func::cust("to_jsonb").arg(fields).into(),
        Engine::Sqlite => fields,
    };
    Query::select()
        .columns([(TOKENS, "id"), (TOKENS, "printer_id")])
        .expr_as(fields, "fields")
        .expr_as(
            epoch(engine, Expr::col((TOKENS, "expires_at"))),
            "expires_at",
        )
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

pub(super) async fn list(pool: &Pool) -> sqlx::Result<Vec<Summary>> {
    let revoked = Expr::col((TOKENS, "revoked"))
        .or(Expr::col((TOKENS, "connection_revision"))
            .ne(Expr::col((PRINTERS, "connection_revision"))))
        .or(current_video().not());
    let query = tokens(pool.engine())
        .column((TOKENS, "label"))
        .expr_as(Expr::col((TOKENS, "video_key")).is_not_null(), "video")
        .expr_as(revoked, "revoked")
        .order_by((TOKENS, "created_at"), Order::Desc)
        .order_by((TOKENS, "id"), Order::Desc)
        .take();
    query_pool!(pool, query, query_as_with, fetch_all)
}

pub(super) async fn lookup(pool: &Pool, hash: &[u8]) -> sqlx::Result<Option<Grant>> {
    let query = tokens(pool.engine())
        .column((TOKENS, "video_key"))
        .and_where(Expr::col((TOKENS, "token_hash")).eq(hash.to_vec()))
        .and_where(Expr::col((TOKENS, "revoked")).not())
        .and_where(Expr::col((TOKENS, "expires_at")).gt(now(pool.engine())))
        .and_where(
            Expr::col((TOKENS, "connection_revision"))
                .eq(Expr::col((PRINTERS, "connection_revision"))),
        )
        .and_where(current_video())
        .take();
    query_pool!(pool, query, query_as_with, fetch_optional)
}

pub(super) async fn revoke(db: &mut Transaction<'_>, id: Uuid) -> sqlx::Result<bool> {
    let query = Query::update()
        .table(TOKENS)
        .value("revoked", true)
        .and_where(Expr::col("id").eq(id))
        .take();
    let result = query_tx!(db, query, query_with, execute)?;
    Ok(result.rows_affected() != 0)
}
