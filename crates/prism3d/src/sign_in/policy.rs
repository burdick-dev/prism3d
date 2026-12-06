use sqlx::PgPool;

pub async fn required(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(pool)
        .await
}

pub async fn set_required(pool: &PgPool, required: bool) -> Result<(), sqlx::Error> {
    sqlx::query("update sign_in_policy set required = $1")
        .bind(required)
        .execute(pool)
        .await?;
    Ok(())
}
