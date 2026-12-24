//! At most one current grant and one short-lived authorization per profile and service.
use sea_query::{
    BinOper, Cond, Condition, Expr, ExprTrait, Func, Keyword, OnConflict, PostgresQueryBuilder,
    Query,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::SERVICE;

const ACCOUNTS: &str = "community_accounts";

fn account(profile: Uuid) -> Condition {
    Cond::all()
        .add(Expr::col("profile_id").eq(profile))
        .add(Expr::col("service").eq(SERVICE))
}

fn pending(profile: Uuid, hash: &[u8]) -> Condition {
    account(profile)
        .add(Expr::col("pending_hash").eq(hash))
        .add(Expr::col("pending_until").gt(Func::cust("now")))
}

fn now_epoch() -> Expr {
    Expr::cust("extract(epoch from now())")
}

#[derive(sqlx::FromRow)]
pub(super) struct Saved {
    pub revision: Uuid,
    pub credential: Option<Vec<u8>>,
    pub checked_at: i64,
}

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> Result<Option<Saved>, sqlx::Error> {
    let (sql, args) = Query::select()
        .column("revision")
        .expr_as(
            Expr::cust("floor(extract(epoch from checked_at))::bigint"),
            "checked_at",
        )
        .expr_as(
            Expr::case(
                Expr::col("expires_at").gt(now_epoch()),
                Expr::col("credential"),
            ),
            "credential",
        )
        .from(ACCOUNTS)
        .cond_where(account(profile))
        .and_where(Expr::col("revision").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

pub(super) async fn begin(
    pool: &PgPool,
    profile: Uuid,
    revision: Option<Uuid>,
    hash: &[u8],
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if revision.is_none() {
        let (sql, args) = Query::insert()
            .into_table(ACCOUNTS)
            .columns(["profile_id", "service"])
            .values([Expr::val(profile), Expr::val(SERVICE)])
            .expect("the profile and service fill both insert columns")
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut *tx)
            .await?;
    }
    let (sql, args) = Query::update()
        .table(ACCOUNTS)
        .value("pending_hash", hash)
        .value("pending_until", Expr::cust("now() + interval '10 minutes'"))
        .value("claimed", false)
        .cond_where(account(profile))
        .and_where(Expr::col("revision").binary(BinOper::Custom("IS NOT DISTINCT FROM"), revision))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result.rows_affected() == 1)
}

/// Consume before exchange, including refusals. Never hold a row lock over network I/O.
pub(super) async fn claim(pool: &PgPool, profile: Uuid, hash: &[u8]) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::update()
        .table(ACCOUNTS)
        .value("claimed", true)
        .cond_where(pending(profile, hash))
        .and_where(Expr::col("claimed").not())
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// A later consent or disconnect invalidates an exchange even after it started.
pub(super) async fn install(
    pool: &PgPool,
    profile: Uuid,
    hash: &[u8],
    revision: Uuid,
    credential: Vec<u8>,
    expires_at: i64,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::update()
        .table(ACCOUNTS)
        .value("revision", revision)
        .value("credential", credential)
        .value("expires_at", expires_at)
        .value("checked_at", Func::cust("now"))
        .value("pending_hash", Keyword::Null)
        .value("pending_until", Keyword::Null)
        .value("claimed", false)
        .cond_where(pending(profile, hash))
        .and_where(Expr::col("claimed"))
        .and_where(Expr::val(expires_at).gt(now_epoch()))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

/// A rejected grant is forgotten, but its status remains available for reconnect.
/// An older success can never revive it or certify a replacement.
pub(super) async fn checked(
    pool: &PgPool,
    profile: Uuid,
    revision: Uuid,
    expiry: Option<i64>,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::update()
        .table(ACCOUNTS)
        .value("checked_at", Func::cust("now"))
        .value(
            "credential",
            Expr::case(Expr::val(expiry).is_not_null(), Expr::col("credential")),
        )
        .value(
            "expires_at",
            Expr::case(
                Expr::val(expiry).is_not_null(),
                Func::cust("least").arg(Expr::col("expires_at")).arg(expiry),
            ),
        )
        .cond_where(account(profile))
        .and_where(Expr::col("revision").eq(revision))
        .and_where(Expr::col("credential").is_not_null())
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}

pub(super) async fn disconnect(
    pool: &PgPool,
    profile: Uuid,
    revision: Uuid,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::delete()
        .from_table(ACCOUNTS)
        .cond_where(account(profile))
        .and_where(Expr::col("revision").eq(revision))
        .build_sqlx(PostgresQueryBuilder);
    let result = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(result.rows_affected() == 1)
}
