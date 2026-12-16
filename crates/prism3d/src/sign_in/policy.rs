use sqlx::PgPool;

pub async fn required(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(pool)
        .await
}

/// Locks the policy row until the transaction ends. Every change that could leave sign-in
/// required with no enabled provider takes this lock first, so two of them cannot interleave.
pub async fn lock(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select required from sign_in_policy for update")
        .fetch_one(&mut **tx)
        .await
}

pub async fn enabled_providers(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    except: Option<uuid::Uuid>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "select count(*) from identity_providers where enabled and id is distinct from $1",
    )
    .bind(except)
    .fetch_one(&mut **tx)
    .await
}

/// Whether any profile holds a passkey, so someone can still sign in with no provider at all.
pub async fn any_passkey(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select exists (select 1 from passkeys)")
        .fetch_one(&mut **tx)
        .await
}

pub async fn set_required(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    required: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query("update sign_in_policy set required = $1")
        .bind(required)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
