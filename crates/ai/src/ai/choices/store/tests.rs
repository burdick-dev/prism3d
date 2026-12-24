use std::pin::pin;
use std::time::Duration;

use sqlx::PgPool;
use test_support::HostDatabase;

use super::*;
use crate::ai::tests::profile;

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
    let db = HostDatabase::start().await;
    let profile = Uuid::from_u128(1);
    let change = begin(&db.pool, profile, Feature::Invoice).await?;

    match &db.pool {
        Pool::Postgres(pool) => {
            assert!(!try_existing_lock(pool, profile).await?);
            assert!(try_existing_lock(pool, Uuid::from_u128(2)).await?);
            change.rollback().await?;
            assert!(try_existing_lock(pool, profile).await?);
        }
        Pool::Sqlite(_) => {
            let mut waiting = pin!(begin(&db.pool, profile, Feature::Invoice));
            assert!(
                tokio::time::timeout(Duration::from_millis(100), &mut waiting)
                    .await
                    .is_err()
            );
            change.rollback().await?;
            waiting.await?.rollback().await?;
        }
    }
    Ok(())
}

async fn providers_with_known_and_future_kind(
    pool: &Pool,
    profile: Uuid,
    known: Uuid,
    newer: Uuid,
) -> sqlx::Result<()> {
    let bytes = b"sealed".as_slice();
    let providers = "insert into ai_providers (id, owner_id, kind, sealed_key) \
         values ($1, $2, 'anthropic', $4), ($3, $2, 'newer', $4)";
    match pool {
        Pool::Postgres(pool) => {
            sqlx::query("alter table ai_providers drop constraint ai_providers_kind_check")
                .execute(pool)
                .await?;
            sqlx::query(sqlx::AssertSqlSafe(providers))
                .bind(known)
                .bind(profile)
                .bind(newer)
                .bind(bytes)
                .execute(pool)
                .await?;
        }
        Pool::Sqlite(pool) => {
            let mut connection = pool.acquire().await?;
            sqlx::query("pragma ignore_check_constraints = on")
                .execute(&mut *connection)
                .await?;
            let inserted = sqlx::query(sqlx::AssertSqlSafe(providers))
                .bind(known)
                .bind(profile)
                .bind(newer)
                .bind(bytes)
                .execute(&mut *connection)
                .await;
            sqlx::query("pragma ignore_check_constraints = off")
                .execute(&mut *connection)
                .await?;
            inserted?;
        }
    }
    Ok(())
}

async fn choose_future_kind(pool: &Pool, profile: Uuid, provider: Uuid) -> sqlx::Result<()> {
    let insert = "insert into ai_model_choices (profile_id, feature, role, provider_id, model) \
         values ($1, 'invoice', 'preferred', $2, 'old-model')";
    match pool {
        Pool::Postgres(pool) => {
            sqlx::query(sqlx::AssertSqlSafe(insert))
                .bind(profile)
                .bind(provider)
                .execute(pool)
                .await?;
        }
        Pool::Sqlite(pool) => {
            sqlx::query(sqlx::AssertSqlSafe(insert))
                .bind(profile)
                .bind(provider)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

async fn stored_preferred(pool: &Pool, profile: Uuid) -> sqlx::Result<(Uuid, String)> {
    let select = "select provider_id, model from ai_model_choices \
         where profile_id = $1 and feature = 'invoice' and role = 'preferred'";
    match pool {
        Pool::Postgres(pool) => {
            sqlx::query_as(sqlx::AssertSqlSafe(select))
                .bind(profile)
                .fetch_one(pool)
                .await
        }
        Pool::Sqlite(pool) => {
            sqlx::query_as(sqlx::AssertSqlSafe(select))
                .bind(profile)
                .fetch_one(pool)
                .await
        }
    }
}

#[tokio::test]
async fn a_sent_choice_replaces_a_role_on_a_provider_kind_added_by_a_newer_version()
-> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let profile = profile(pool).await?;
    let known = Uuid::new_v4();
    let newer = Uuid::new_v4();
    providers_with_known_and_future_kind(pool, profile, known, newer).await?;
    choose_future_kind(pool, profile, newer).await?;

    let mut change = begin(pool, profile, Feature::Invoice).await?;
    let (preferred, backup) = read((&mut change).into(), profile, Feature::Invoice).await?;
    assert!(preferred.is_none() && backup.is_none());
    save(&mut change, profile, Feature::Invoice, None, None).await?;
    change.commit().await?;
    assert_eq!(
        stored_preferred(pool, profile).await?,
        (newer, "old-model".to_owned())
    );

    let mut change = begin(pool, profile, Feature::Invoice).await?;
    assert_eq!(
        usable(&mut change, profile, &[known, newer]).await?,
        [known]
    );
    let chosen = Chosen {
        provider: known,
        model: "new-model".to_owned(),
    };
    save(&mut change, profile, Feature::Invoice, Some(chosen), None).await?;
    change.commit().await?;
    assert_eq!(
        stored_preferred(pool, profile).await?,
        (known, "new-model".to_owned())
    );
    Ok(())
}
