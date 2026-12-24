use test_support::HostDatabase;

use super::*;
use crate::ai::choices::store::{self as choices, Chosen, Feature};
use crate::ai::tests::{profile, saved};

fn writing(address: &str) -> Writing<'_> {
    Writing {
        owner: None,
        kind: Kind::OpenaiCompatible,
        address: Some(address),
        confirmed_host: None,
        sealed_key: None,
        sealed_by: None,
        keeps_key: false,
    }
}

#[test]
fn only_a_confirmed_local_service_with_no_key_is_the_workshops() {
    let compatible = Kind::OpenaiCompatible;
    assert!(for_workshop(compatible, Some("ollama:11434"), false));
    assert!(!for_workshop(compatible, Some("ollama:11434"), true));
    assert!(!for_workshop(compatible, None, false));
    assert!(!for_workshop(Kind::Anthropic, Some("ollama:11434"), false));
}

#[test]
fn a_new_address_drops_the_key() {
    let current = Saved {
        id: Uuid::nil(),
        owner: Some(Uuid::nil()),
        kind: Kind::OpenaiCompatible,
        address: Some("https://a.example/v1".to_string()),
        confirmed_host: None,
        sealed_key: Some(b"sealed".to_vec()),
        updated_at: Utc::now(),
    };
    let kept = kept_key(current.clone(), &writing("https://a.example/v1"));
    assert_eq!(kept.as_deref(), Some(b"sealed".as_slice()));
    assert_eq!(kept_key(current, &writing("https://b.example/v1")), None);
}

#[tokio::test]
async fn shared_duplicates_are_refused_without_exposing_another_profiles_provider()
-> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let ada = profile(pool).await?;
    let bob = profile(pool).await?;
    let shared = Writing {
        confirmed_host: Some("ollama:11434"),
        ..writing("http://ollama:11434")
    };
    let personal = Writing {
        owner: Some(ada),
        ..writing("https://models.example/v1")
    };
    let bobs = Writing {
        owner: Some(bob),
        ..personal
    };

    let mut tx = pool.begin().await?;
    let workshop = saved(add(&mut tx, Uuid::new_v4(), &shared).await?);
    assert!(matches!(
        add(&mut tx, Uuid::new_v4(), &shared).await?,
        Outcome::Duplicate
    ));
    let a = saved(add(&mut tx, Uuid::new_v4(), &personal).await?);
    let b = saved(add(&mut tx, Uuid::new_v4(), &bobs).await?);
    tx.commit().await?;

    let visible = list(pool, ada)
        .await?
        .into_iter()
        .map(|saved| saved.id)
        .collect::<Vec<_>>();
    assert_eq!(visible.len(), 2);
    assert!(visible.contains(&workshop.id) && visible.contains(&a.id));
    assert!(one(pool, ada, b.id).await?.is_none());
    let mut tx = pool.begin().await?;
    assert!(remove(&mut tx, ada, b.id).await?.is_none());
    tx.commit().await?;
    assert!(one(pool, bob, b.id).await?.is_some());
    Ok(())
}

#[tokio::test]
async fn editing_advances_the_revision_even_with_an_unchanged_transaction_clock() -> sqlx::Result<()>
{
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let owner = profile(pool).await?;
    let original = Writing {
        owner: Some(owner),
        ..writing("https://a.example/v1")
    };
    let id = Uuid::new_v4();
    let mut tx = pool.begin().await?;
    let first = saved(add(&mut tx, id, &original).await?);
    let edited = saved(change(&mut tx, owner, id, first.updated_at, &original).await?);
    assert!(edited.updated_at > first.updated_at);
    assert!(matches!(
        change(&mut tx, owner, id, first.updated_at, &original).await?,
        Outcome::Changed
    ));
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
async fn moving_a_provider_clears_its_choice_only_on_commit() -> sqlx::Result<()> {
    let db = HostDatabase::start().await;
    let pool = &db.pool;
    let owner = profile(pool).await?;
    let original = Writing {
        owner: Some(owner),
        ..writing("https://a.example/v1")
    };
    let moved = Writing {
        address: Some("https://b.example/v1"),
        ..original
    };
    let id = Uuid::new_v4();
    let choice = Chosen {
        provider: id,
        model: "preferred-model".into(),
    };
    let mut tx = pool.begin().await?;
    let first = saved(add(&mut tx, id, &original).await?);
    choices::save(&mut tx, owner, Feature::Invoice, Some(choice.clone()), None).await?;
    tx.commit().await?;

    let mut tx = pool.begin().await?;
    assert!(matches!(
        change(&mut tx, owner, id, first.updated_at, &moved).await?,
        Outcome::Saved(_)
    ));
    tx.rollback().await?;
    assert_eq!(
        one(pool, owner, id)
            .await?
            .expect("provider kept")
            .updated_at,
        first.updated_at
    );
    let (preferred, _) = choices::read(pool.into(), owner, Feature::Invoice).await?;
    assert_eq!(preferred.as_ref().map(choices::Held::chosen), Some(choice));

    let mut tx = pool.begin().await?;
    assert!(matches!(
        change(&mut tx, owner, id, first.updated_at, &moved).await?,
        Outcome::Saved(_)
    ));
    tx.commit().await?;
    let (preferred, _) = choices::read(pool.into(), owner, Feature::Invoice).await?;
    assert!(preferred.is_none());
    Ok(())
}
