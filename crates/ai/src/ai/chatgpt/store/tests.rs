use std::pin::pin;
use std::time::Duration;

use test_support::HostDatabase;

use super::*;
use crate::ai::store as providers;
use crate::ai::tests::{profile, saved, test_key};
use crate::ai::vault::Bound;

fn pending() -> Pending {
    Pending {
        state: "example-state".to_owned(),
        verifier: "example-verifier".to_owned(),
        nonce: "example-nonce".to_owned(),
        client_id: None,
        replaces: None,
    }
}

async fn expired_sign_in(pool: &Pool) -> sqlx::Result<(Uuid, Pending)> {
    let profile = profile(pool).await?;
    let pending = pending();
    begin(pool, profile, &pending).await?;
    match pool {
        Pool::Postgres(pool) => {
            sqlx::query(
                "update ai_chatgpt_sign_ins set expires_at = '2000-01-01T00:00:00.000000Z'",
            )
            .execute(pool)
            .await?;
        }
        Pool::Sqlite(pool) => {
            sqlx::query(
                "update ai_chatgpt_sign_ins set expires_at = '2000-01-01T00:00:00.000000Z'",
            )
            .execute(pool)
            .await?;
        }
    }
    Ok((profile, pending))
}

#[tokio::test]
async fn an_expired_sign_in_cannot_be_found_or_consumed() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let (profile, pending) = expired_sign_in(&db.pool).await?;

    assert!(find(&db.pool, profile, &pending.state).await?.is_none());
    assert!(!take(&db.pool, profile, &pending.state).await?);
    Ok(())
}

#[tokio::test]
async fn starting_a_sign_in_discards_expired_state() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let (profile, pending) = expired_sign_in(&db.pool).await?;

    begin(&db.pool, profile, &pending).await?;
    assert!(take(&db.pool, profile, &pending.state).await?);
    Ok(())
}

#[tokio::test]
async fn only_the_initiating_profile_can_consume_a_sign_in_and_only_once() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let owner = profile(&db.pool).await?;
    let other = profile(&db.pool).await?;
    let id = Uuid::new_v4();
    let revision = "2025-01-01T00:00:00.123456Z"
        .parse()
        .expect("valid revision");
    let pending = Pending {
        replaces: Some(Replacing { id, revision }),
        ..pending()
    };
    begin(&db.pool, owner, &pending).await?;
    assert!(find(&db.pool, other, &pending.state).await?.is_none());
    assert!(!take(&db.pool, other, &pending.state).await?);
    let replacing = find(&db.pool, owner, &pending.state)
        .await?
        .and_then(|pending| pending.replaces)
        .expect("pending replacement");
    assert_eq!(replacing.id, id);
    assert_eq!(replacing.revision, revision);

    let (first, second) = tokio::try_join!(
        take(&db.pool, owner, &pending.state),
        take(&db.pool, owner, &pending.state),
    )?;
    assert_ne!(first, second);
    assert!(find(&db.pool, owner, &pending.state).await?.is_none());
    Ok(())
}

/// Commit only a successful finish, as the HTTP route does.
async fn finish(
    pool: &Pool,
    bound: Bound,
    replaces: Option<DateTime<Utc>>,
    client_id: &str,
    token: &str,
) -> sqlx::Result<Outcome> {
    let key = test_key("01");
    let sealed = key.seal(bound, token).expect("seal a test token");
    let writing = Writing {
        owner: bound.owner,
        kind: bound.kind,
        address: None,
        confirmed_host: None,
        sealed_key: Some(&sealed),
        sealed_by: Some(&key),
        keeps_key: false,
    };
    let saving = Saving {
        id: bound.id,
        owner: bound.owner.expect("personal ChatGPT connection"),
        replaces,
        client_id,
        writing: &writing,
    };
    let mut tx = pool.begin().await?;
    let outcome = save(&mut tx, &saving).await?;
    if let Outcome::Saved(saved) = &outcome {
        assert_eq!(saved.sealed_key.as_deref(), Some(sealed.as_slice()));
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(outcome)
}

fn binding(owner: Uuid) -> Bound {
    Bound {
        id: Uuid::new_v4(),
        owner: Some(owner),
        kind: Kind::Chatgpt,
    }
}

#[tokio::test]
async fn different_first_client_ids_cannot_both_save_a_credential() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let ada = profile(pool).await?;
    let bob = profile(pool).await?;
    let a = binding(ada);
    let b = binding(bob);
    let installation = host(pool).await?;
    assert!(installation.client_id.is_none());

    let (first, second) = tokio::try_join!(
        finish(pool, a, None, "client-a", "token-a"),
        finish(pool, b, None, "client-b", "token-b"),
    )?;
    let (winning_client, winner, loser) = match (first, second) {
        (Outcome::Saved(_), Outcome::Changed) => ("client-a", a, (bob, b.id)),
        (Outcome::Changed, Outcome::Saved(_)) => ("client-b", b, (ada, a.id)),
        (first, second) => panic!("expected one sign-in to win, got {first:?} and {second:?}"),
    };
    let kept = host(pool).await?;
    assert_eq!(kept.host_id, installation.host_id);
    assert_eq!(kept.client_id.as_deref(), Some(winning_client));
    assert!(
        providers::one(pool, winner.owner.expect("owner"), winner.id)
            .await?
            .is_some()
    );
    assert!(providers::one(pool, loser.0, loser.1).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn two_replacements_of_the_same_revision_cannot_both_save() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let owner = profile(pool).await?;
    let bound = binding(owner);
    host(pool).await?;
    let original = saved(finish(pool, bound, None, "client", "original").await?);
    let revision = Some(original.updated_at);

    let (first, second) = tokio::try_join!(
        finish(pool, bound, revision, "client", "new-a"),
        finish(pool, bound, revision, "client", "new-b"),
    )?;
    let winner = match (first, second) {
        (Outcome::Saved(winner), Outcome::Changed) | (Outcome::Changed, Outcome::Saved(winner)) => {
            winner
        }
        outcomes => panic!("expected one replacement to win, got {outcomes:?}"),
    };
    assert!(winner.updated_at > original.updated_at);
    let kept = providers::one(pool, owner, bound.id)
        .await?
        .expect("connection remains");
    assert_eq!(kept.sealed_key, winner.sealed_key);
    assert_eq!(kept.updated_at, winner.updated_at);
    Ok(())
}

#[tokio::test]
async fn a_concurrent_refresh_reads_the_renewed_bytes_without_changing_the_revision()
-> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let owner = profile(pool).await?;
    let bound = binding(owner);
    host(pool).await?;
    let original = saved(finish(pool, bound, None, "client", "original").await?);
    let mut first = pool.begin().await?;
    assert_eq!(held(&mut first, bound.id).await?, original.sealed_key);

    let mut waiting = pin!(async {
        let mut second = pool.begin().await?;
        let bytes = held(&mut second, bound.id).await?;
        second.rollback().await?;
        Ok::<_, sqlx::Error>(bytes)
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut waiting)
            .await
            .is_err()
    );
    let renewed = test_key("01")
        .seal(bound, "renewed")
        .expect("seal renewed token");
    refreshed(&mut first, bound.id, &renewed).await?;
    first.commit().await?;
    assert_eq!(waiting.await?.as_deref(), Some(renewed.as_slice()));
    let kept = providers::one(pool, owner, bound.id)
        .await?
        .expect("connection remains");
    assert_eq!(kept.updated_at, original.updated_at);
    Ok(())
}
