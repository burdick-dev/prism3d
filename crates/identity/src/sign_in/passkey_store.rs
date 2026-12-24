//! Passkeys as the database keeps them (ADR 0004).

use sea_query::{Asterisk, Expr, ExprTrait, Func, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;
use webauthn_rs::prelude::AuthenticationResult;
use webauthn_rs::prelude::CredentialID;
use webauthn_rs::prelude::Passkey;

use super::cookie::Way;

/// True while passkey `id` is still on `profile`.
pub async fn passkey_of(pool: &PgPool, id: Uuid, profile: Uuid) -> Result<bool, sqlx::Error> {
    let (sql, args) = Query::select()
        .expr(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from("passkeys")
                .and_where(owned_key(id, profile))
                .take(),
        ))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

/// The credential ids of every passkey on `profile`, so a device that holds one is not asked to
/// make another, which would replace it there.
pub async fn credential_ids(
    pool: &PgPool,
    profile: Uuid,
) -> Result<Vec<CredentialID>, sqlx::Error> {
    let (sql, args) = Query::select()
        .column("credential_id")
        .from("passkeys")
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    let ids: Vec<Vec<u8>> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await?;
    Ok(ids.into_iter().collect())
}

/// Hold the exact credential after locking its profile. A configured
/// provider cannot go while the service runs, but the link can.
pub async fn hold_way(
    change: &mut PgConnection,
    way: Way,
    profile: Uuid,
) -> Result<bool, sqlx::Error> {
    let (table, column, id) = match way {
        Way::Passkey(id) => ("passkeys", "id", id),
        Way::Linked { link, .. } => ("profile_sign_ins", "link_id", link),
    };
    let (sql, args) = Query::select()
        .column(column)
        .from(table)
        .and_where(Expr::col(column).eq(id))
        .and_where(Expr::col("profile_id").eq(profile))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    let held: Option<Uuid> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(change)
        .await?;
    Ok(held.is_some())
}

/// A passkey found by the credential id a browser sent, with the profile it is on.
pub struct Stored {
    pub id: Uuid,
    pub profile: Uuid,
    pub passkey: Passkey,
}

pub async fn by_credential(
    pool: &PgPool,
    credential: &[u8],
) -> Result<Option<Stored>, sqlx::Error> {
    let (sql, args) = Query::select()
        .columns(["id", "profile_id", "credential"])
        .from("passkeys")
        .and_where(Expr::col("credential_id").eq(credential))
        .build_sqlx(PostgresQueryBuilder);
    let row: Option<(Uuid, Uuid, Json<Passkey>)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|(id, profile, passkey)| Stored {
        id,
        profile,
        passkey: passkey.0,
    }))
}

/// Records a sign-in with passkey `id`: when it happened, and the counter the passkey reported.
/// The saved passkey is held and read again first, so two sign-ins at once keep the higher counter.
pub async fn used(
    pool: &PgPool,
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
    let (sql, args) = Query::update()
        .table("passkeys")
        .value("credential", credential)
        .value("last_used_at", Expr::current_timestamp())
        .and_where(Expr::col("id").eq(id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Some(version))
}

async fn hold_for_use(
    db: &mut PgConnection,
    id: Uuid,
    profile: Uuid,
) -> sqlx::Result<Option<(Json<Passkey>, i64)>> {
    // SeaQuery supports one locking clause. Preserve the shared profile and exclusive passkey
    // locks in one read, rather than locking the profile more strongly or taking a second snapshot.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query_as(
        "select k.credential, p.access_version from profiles p
         join passkeys k on k.profile_id=p.id
         where k.id=$1 and p.id=$2 and not p.suspended for share of p for update of k",
    )
    .bind(id)
    .bind(profile)
    .fetch_optional(db)
    .await
}

/// Adds `passkey` to `profile` with its label, and returns its id.
pub async fn add(
    change: &mut PgConnection,
    profile: Uuid,
    passkey: &Passkey,
    label: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    let credential =
        serde_json::to_value(passkey).map_err(|error| sqlx::Error::Encode(error.into()))?;
    let (sql, args) = Query::insert()
        .into_table("passkeys")
        .columns(["id", "profile_id", "credential_id", "credential", "label"])
        .values_panic([
            Expr::val(id),
            Expr::val(profile),
            Expr::val(passkey.cred_id().as_ref() as &[u8]),
            Expr::val(credential),
            Expr::val(label),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await?;
    Ok(id)
}

pub(super) async fn rename(
    db: &mut PgConnection,
    id: Uuid,
    profile: Uuid,
    label: &str,
) -> sqlx::Result<bool> {
    let (sql, args) = Query::update()
        .table("passkeys")
        .value("label", label)
        .and_where(owned_key(id, profile))
        .build_sqlx(PostgresQueryBuilder);
    let renamed = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(renamed.rows_affected() != 0)
}

pub(super) async fn removal_status(
    db: &mut PgConnection,
    id: Uuid,
    profile: Uuid,
) -> sqlx::Result<(bool, i64)> {
    let (sql, args) = Query::select()
        .expr(Expr::cust_with_expr(
            "coalesce(bool_or($1), false)",
            Expr::col("id").eq(id),
        ))
        .expr(Func::count(Expr::col(Asterisk)))
        .from("passkeys")
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

pub(super) async fn remove(db: &mut PgConnection, id: Uuid, profile: Uuid) -> sqlx::Result<()> {
    let (sql, args) = Query::delete()
        .from_table("passkeys")
        .and_where(owned_key(id, profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

fn owned_key(id: Uuid, profile: Uuid) -> Expr {
    Expr::col("id")
        .eq(id)
        .and(Expr::col("profile_id").eq(profile))
}
