//! Passkeys as the database keeps them (ADR 0004).

use prism3d_host_db::{Pool, Transaction, query_pool, query_tx};
use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use sqlx::types::Json;
use uuid::Uuid;
use webauthn_rs::prelude::AuthenticationResult;
use webauthn_rs::prelude::CredentialID;
use webauthn_rs::prelude::Passkey;

use super::cookie::Way;
use crate::database::lock;

/// True while passkey `id` is still on `profile`.
pub async fn passkey_of(pool: &Pool, id: Uuid, profile: Uuid) -> Result<bool, sqlx::Error> {
    let select = Query::select()
        .expr(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from("passkeys")
                .and_where(owned_key(id, profile))
                .take(),
        ))
        .take();
    query_pool!(pool, select, query_scalar_with, fetch_one)
}

/// The credential ids of every passkey on `profile`, so a device that holds one is not asked to
/// make another, which would replace it there.
pub async fn credential_ids(pool: &Pool, profile: Uuid) -> Result<Vec<CredentialID>, sqlx::Error> {
    let select = Query::select()
        .column("credential_id")
        .from("passkeys")
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    let ids: Vec<Vec<u8>> = query_pool!(pool, select, query_scalar_with, fetch_all)?;
    Ok(ids.into_iter().collect())
}

/// Hold the exact credential after locking its profile. A configured
/// provider cannot go while the service runs, but the link can.
pub async fn hold_way(
    change: &mut Transaction<'_>,
    way: Way,
    profile: Uuid,
) -> Result<bool, sqlx::Error> {
    let (table, column, id) = match way {
        Way::Passkey(id) => ("passkeys", "id", id),
        Way::Linked { link, .. } => ("profile_sign_ins", "link_id", link),
    };
    let mut select = Query::select()
        .column(column)
        .from(table)
        .and_where(Expr::col(column).eq(id))
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    lock(&mut select, change.engine(), LockType::Share);
    let held: Option<Uuid> = query_tx!(change, select, query_scalar_with, fetch_optional)?;
    Ok(held.is_some())
}

/// A passkey found by the credential id a browser sent, with the profile it is on.
pub struct Stored {
    pub id: Uuid,
    pub profile: Uuid,
    pub passkey: Passkey,
}

pub async fn by_credential(pool: &Pool, credential: &[u8]) -> Result<Option<Stored>, sqlx::Error> {
    let select = Query::select()
        .columns(["id", "profile_id", "credential"])
        .from("passkeys")
        .and_where(Expr::col("credential_id").eq(credential))
        .take();
    let row: Option<(Uuid, Uuid, Json<Passkey>)> =
        query_pool!(pool, select, query_as_with, fetch_optional)?;
    Ok(row.map(|(id, profile, passkey)| Stored {
        id,
        profile,
        passkey: passkey.0,
    }))
}

/// Records a sign-in with passkey `id`: when it happened, and the counter the passkey reported.
/// The saved passkey is held and read again first, so two sign-ins at once keep the higher counter.
pub async fn used(
    pool: &Pool,
    id: Uuid,
    profile: Uuid,
    result: &AuthenticationResult,
) -> Result<Option<i64>, sqlx::Error> {
    let mut change = pool.begin().await?;
    super::permissions::confirm(&mut change, profile).await?;
    let Some((Json(mut passkey), version)) = hold_for_use(&mut change, id, profile).await? else {
        return Ok(None);
    };
    passkey.update_credential(result);
    let credential =
        serde_json::to_value(&passkey).map_err(|error| sqlx::Error::Encode(error.into()))?;
    let update = Query::update()
        .table("passkeys")
        .value("credential", credential)
        .value("last_used_at", change.now())
        .and_where(Expr::col("id").eq(id))
        .take();
    query_tx!(&mut change, update, query_with, execute)?;
    change.commit().await?;
    Ok(Some(version))
}

async fn hold_for_use(
    tx: &mut Transaction<'_>,
    id: Uuid,
    profile: Uuid,
) -> sqlx::Result<Option<(Json<Passkey>, i64)>> {
    let select = Query::select()
        .columns([("k", "credential"), ("p", "access_version")])
        .from_as("profiles", "p")
        .join_as(
            JoinType::InnerJoin,
            "passkeys",
            "k",
            Expr::col(("k", "profile_id")).eq(Expr::col(("p", "id"))),
        )
        .and_where(Expr::col(("k", "id")).eq(id))
        .and_where(Expr::col(("p", "id")).eq(profile))
        .and_where(Expr::col(("p", "suspended")).not())
        .take();
    if let Transaction::Postgres(db) = tx {
        // SeaQuery supports one locking clause. Keep both locks in the same read.
        let (mut sql, args) = select.build_sqlx(PostgresQueryBuilder);
        sql.push_str(" FOR SHARE OF p FOR UPDATE OF k");
        return sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(&mut **db)
            .await;
    }
    query_tx!(tx, select, query_as_with, fetch_optional)
}

/// Adds `passkey` to `profile` with its label, and returns its id.
pub async fn add(
    change: &mut Transaction<'_>,
    profile: Uuid,
    passkey: &Passkey,
    label: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    let credential =
        serde_json::to_value(passkey).map_err(|error| sqlx::Error::Encode(error.into()))?;
    let insert = Query::insert()
        .into_table("passkeys")
        .columns(["id", "profile_id", "credential_id", "credential", "label"])
        .values_panic([
            Expr::val(id),
            Expr::val(profile),
            Expr::val(passkey.cred_id().as_ref() as &[u8]),
            Expr::val(credential),
            Expr::val(label),
        ])
        .take();
    query_tx!(change, insert, query_with, execute)?;
    Ok(id)
}

pub(super) async fn rename(
    db: &mut Transaction<'_>,
    id: Uuid,
    profile: Uuid,
    label: &str,
) -> sqlx::Result<bool> {
    let update = Query::update()
        .table("passkeys")
        .value("label", label)
        .and_where(owned_key(id, profile))
        .take();
    let renamed = query_tx!(db, update, query_with, execute)?;
    Ok(renamed.rows_affected() != 0)
}

pub(super) async fn removal_status(
    db: &mut Transaction<'_>,
    id: Uuid,
    profile: Uuid,
) -> sqlx::Result<(bool, i64)> {
    let select = Query::select()
        .expr(Func::count(Expr::case(Expr::col("id").eq(id), 1)).gt(0))
        .expr(Func::count(Expr::col(Asterisk)))
        .from("passkeys")
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    query_tx!(db, select, query_as_with, fetch_one)
}

pub(super) async fn remove(db: &mut Transaction<'_>, id: Uuid, profile: Uuid) -> sqlx::Result<()> {
    let delete = Query::delete()
        .from_table("passkeys")
        .and_where(owned_key(id, profile))
        .take();
    query_tx!(db, delete, query_with, execute)?;
    Ok(())
}

fn owned_key(id: Uuid, profile: Uuid) -> Expr {
    Expr::col("id")
        .eq(id)
        .and(Expr::col("profile_id").eq(profile))
}
