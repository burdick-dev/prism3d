use super::{Chosen, Feature, begin, save};
use sqlx::PgPool;
use uuid::Uuid;

async fn try_existing_lock(pool: &PgPool, profile: Uuid) -> sqlx::Result<bool> {
    // Use the key an older process takes, not the builder's expression or role name.
    sqlx::query_scalar(
        "select pg_try_advisory_xact_lock(hashtextextended($1::text || ':invoice', 0))",
    )
    .bind(profile)
    .fetch_one(pool)
    .await
}

#[tokio::test]
async fn model_choice_changes_keep_the_existing_profile_lock_until_transaction_end()
-> sqlx::Result<()> {
    let db = test_support::host_database().await;
    let profile = Uuid::from_u128(1);
    let change = begin(&db.pool, profile, Feature::Invoice).await?;

    assert!(!try_existing_lock(&db.pool, profile).await?);
    assert!(try_existing_lock(&db.pool, Uuid::from_u128(2)).await?);
    change.rollback().await?;
    assert!(try_existing_lock(&db.pool, profile).await?);
    Ok(())
}

#[tokio::test]
async fn a_sent_choice_replaces_a_role_on_a_provider_kind_added_by_a_newer_version()
-> sqlx::Result<()> {
    let db = test_support::host_database().await;
    let profile = Uuid::from_u128(1);
    let known = Uuid::from_u128(2);
    sqlx::query("insert into profiles (id, name) values ($1, 'A test profile')")
        .bind(profile)
        .execute(&db.pool)
        .await?;
    sqlx::query("alter table ai_providers drop constraint ai_providers_kind_check")
        .execute(&db.pool)
        .await?;
    let newer = Uuid::from_u128(3);
    sqlx::query(
        "insert into ai_providers (id, owner_id, kind, sealed_key) \
         values ($1, $2, 'anthropic', ''::bytea), ($3, $2, 'newer', ''::bytea)",
    )
    .bind(known)
    .bind(profile)
    .bind(newer)
    .execute(&db.pool)
    .await?;
    sqlx::query(
        "insert into ai_model_choices (profile_id, feature, role, provider_id, model) \
         values ($1, 'invoice', 'preferred', $2, 'old-model')",
    )
    .bind(profile)
    .bind(newer)
    .execute(&db.pool)
    .await?;

    let mut change = begin(&db.pool, profile, Feature::Invoice).await?;
    let chosen = Chosen {
        provider: known,
        model: "new-model".to_owned(),
    };
    save(&mut change, profile, Feature::Invoice, Some(chosen), None).await?;
    change.commit().await?;

    let stored: (Uuid, String) = sqlx::query_as(
        "select provider_id, model from ai_model_choices \
         where profile_id = $1 and feature = 'invoice' and role = 'preferred'",
    )
    .bind(profile)
    .fetch_one(&db.pool)
    .await?;
    assert_eq!(stored, (known, "new-model".to_owned()));
    Ok(())
}
