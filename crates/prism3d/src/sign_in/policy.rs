use sqlx::PgPool;

pub async fn required(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(pool)
        .await
}

/// Locks the policy row until the transaction ends, so a change to who may sign in and a change to
/// whether sign-in is required cannot interleave.
pub async fn lock(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select required from sign_in_policy for update")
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
