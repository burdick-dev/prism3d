use std::pin::pin;
use std::time::Duration;

use test_support::HostDatabase;

use super::*;
use crate::ai::choices::store as choices;
use crate::ai::store::{self, Outcome, Saved, Writing};
use crate::ai::tests::{profile, saved, test_key};

async fn connect(
    tx: &mut Transaction<'_>,
    profile: Uuid,
    key: &SettingsKey,
) -> sqlx::Result<Saved> {
    let bound = Bound {
        id: Uuid::new_v4(),
        owner: Some(profile),
        kind: Kind::Openai,
    };
    let sealed = key
        .seal(bound, "test-provider-key")
        .expect("seal provider key");
    let provider = saved(store::add(tx, bound.id, &writing(bound, &sealed, key)).await?);
    assert_eq!(provider.sealed_key.as_deref(), Some(sealed.as_slice()));
    Ok(provider)
}

fn writing<'a>(bound: Bound, sealed: &'a [u8], key: &'a SettingsKey) -> Writing<'a> {
    Writing {
        owner: bound.owner,
        kind: bound.kind,
        address: None,
        confirmed_host: None,
        sealed_key: Some(sealed),
        sealed_by: Some(key),
        keeps_key: false,
    }
}

async fn fail_adoption(pool: &Pool) -> sqlx::Result<()> {
    match pool {
        Pool::Postgres(pool) => {
            sqlx::raw_sql(
                "create function refuse_adoption() returns trigger language plpgsql as $$
                    begin raise exception 'test: cannot store the new check'; end; $$;
                 create trigger refuse_adoption before update on ai_settings_key_check
                    for each row execute function refuse_adoption()",
            )
            .execute(pool)
            .await?;
        }
        Pool::Sqlite(pool) => {
            sqlx::query(
                "create trigger refuse_adoption before update on ai_settings_key_check
                    begin select raise(abort, 'test: cannot store the new check'); end",
            )
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

async fn allow_adoption(pool: &Pool) -> sqlx::Result<()> {
    match pool {
        Pool::Postgres(pool) => {
            sqlx::query("drop trigger refuse_adoption on ai_settings_key_check")
                .execute(pool)
                .await?;
        }
        Pool::Sqlite(pool) => {
            sqlx::query("drop trigger refuse_adoption")
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_failed_key_adoption_keeps_the_original_check_provider_and_choice() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let owner = profile(pool).await?;
    let old = test_key("01");
    let next = test_key("02");
    let mut tx = pool.begin().await?;
    let provider = connect(&mut tx, owner, &old).await?;
    let choice = choices::Chosen {
        provider: provider.id,
        model: "my-model".into(),
    };
    choices::save(
        &mut tx,
        owner,
        choices::Feature::Invoice,
        Some(choice.clone()),
        None,
    )
    .await?;
    tx.commit().await?;

    assert!(checked(pool, Some(next.clone()), false).await?.is_none());
    fail_adoption(pool).await?;
    assert!(matches!(
        checked(pool, Some(next.clone()), true).await,
        Err(sqlx::Error::Database(_))
    ));
    assert!(keeps_host_keys(pool, &old).await?);
    assert!(!keeps_host_keys(pool, &next).await?);
    let kept = store::one(pool, owner, provider.id)
        .await?
        .expect("provider survives rollback");
    assert_eq!(kept.sealed_key, provider.sealed_key);
    let (preferred, _) = choices::read(pool.into(), owner, choices::Feature::Invoice).await?;
    assert_eq!(preferred.as_ref().map(choices::Held::chosen), Some(choice));

    allow_adoption(pool).await?;
    assert!(checked(pool, Some(next.clone()), true).await?.is_some());
    assert!(keeps_host_keys(pool, &next).await?);
    assert!(!keeps_host_keys(pool, &old).await?);
    assert!(store::one(pool, owner, provider.id).await?.is_none());
    let (preferred, backup) = choices::read(pool.into(), owner, choices::Feature::Invoice).await?;
    assert!(preferred.is_none() && backup.is_none());
    Ok(())
}

#[tokio::test]
async fn rotation_waits_for_a_credential_write_and_then_fences_the_old_key() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let owner = profile(pool).await?;
    let old = test_key("01");
    let next = test_key("02");
    assert!(checked(pool, Some(old.clone()), false).await?.is_some());
    let mut tx = pool.begin().await?;
    let provider = connect(&mut tx, owner, &old).await?;

    let mut rotating = pin!(checked(pool, Some(next.clone()), true));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut rotating)
            .await
            .is_err()
    );
    tx.commit().await?;
    assert!(rotating.await?.is_some());
    assert!(store::one(pool, owner, provider.id).await?.is_none());

    let mut tx = pool.begin().await?;
    let bound = Bound {
        id: Uuid::new_v4(),
        ..provider.bound()
    };
    let sealed = old.seal(bound, "old-key").expect("seal using stale key");
    let refused = store::add(&mut tx, bound.id, &writing(bound, &sealed, &old)).await?;
    assert!(matches!(refused, Outcome::KeyMismatch));
    tx.rollback().await?;
    assert!(store::one(pool, owner, bound.id).await?.is_none());
    assert!(keeps_host_keys(pool, &next).await?);
    Ok(())
}
