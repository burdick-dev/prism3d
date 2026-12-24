use super::{Pending, begin, find, take};
use sqlx::PgPool;
use uuid::Uuid;

async fn expired_sign_in(pool: &PgPool) -> sqlx::Result<(Uuid, Pending)> {
    let profile = Uuid::from_u128(1);
    sqlx::query("insert into profiles (id, name) values ($1, 'A test profile')")
        .bind(profile)
        .execute(pool)
        .await?;
    let pending = Pending {
        state: "example-state".to_owned(),
        verifier: "example-verifier".to_owned(),
        nonce: "example-nonce".to_owned(),
        client_id: None,
        replaces: None,
    };
    sqlx::query(
        "insert into ai_chatgpt_sign_ins (state, verifier, nonce, expires_at, profile_id) \
         values ($1, $2, $3, '-infinity', $4)",
    )
    .bind(&pending.state)
    .bind(&pending.verifier)
    .bind(&pending.nonce)
    .bind(profile)
    .execute(pool)
    .await?;
    Ok((profile, pending))
}

#[tokio::test]
async fn an_expired_sign_in_cannot_be_found_or_consumed() -> sqlx::Result<()> {
    let db = test_support::host_database().await;
    let (profile, pending) = expired_sign_in(&db.pool).await?;

    assert!(find(&db.pool, profile, &pending.state).await?.is_none());
    assert!(!take(&db.pool, profile, &pending.state).await?);
    Ok(())
}

#[tokio::test]
async fn starting_a_sign_in_discards_expired_state() -> sqlx::Result<()> {
    let db = test_support::host_database().await;
    let (profile, pending) = expired_sign_in(&db.pool).await?;

    begin(&db.pool, profile, &pending).await?;
    assert!(take(&db.pool, profile, &pending.state).await?);
    Ok(())
}
