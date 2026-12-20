pub async fn required(db: impl sqlx::PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select required from sign_in_policy")
        .fetch_one(db)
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
