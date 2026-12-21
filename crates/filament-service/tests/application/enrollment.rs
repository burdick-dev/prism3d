//! Exercise the host's enrollment operations against Filament's own database,
//! without starting Prism3D or exposing a login endpoint.

use filament_service::migrate_standalone;
use prism3d_identity::profiles::{self, Admission, Arrival};
use prism3d_identity::{PermissionError, bootstrap, device_codes};
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

fn arrival(subject: &str, code: Option<Uuid>) -> Arrival<'_> {
    Arrival {
        issuer: "https://issuer.invalid",
        provider_name: "Example",
        subject,
        name: subject,
        code,
    }
}

async fn setup(pool: &PgPool) -> sqlx::Result<Uuid> {
    migrate_standalone(pool).await.unwrap();
    let code = profiles::setup_code(pool).await?.expect("empty roster");
    Ok(profiles::good_code(pool, &code).await?.expect("setup"))
}

async fn enroll(pool: &PgPool, subject: &str, code: Uuid) -> sqlx::Result<Uuid> {
    let Admission::Joined(id) = profiles::admit(pool, &arrival(subject, Some(code))).await? else {
        panic!("expected a new profile");
    };
    Ok(id)
}

#[tokio::test]
async fn standalone_setup_has_one_winner_even_with_two_verified_accounts() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    let code = setup(pool).await?;
    assert!(matches!(
        bootstrap::recovery_code(pool).await,
        Err(PermissionError::Conflict)
    ));
    assert_eq!(
        profiles::admit(pool, &arrival("Ada", None)).await?,
        Admission::Unknown
    );
    let ada = arrival("Ada", Some(code));
    let grace = arrival("Grace", Some(code));
    let (first, second) =
        tokio::try_join!(profiles::admit(pool, &ada), profiles::admit(pool, &grace))?;
    assert!(matches!(
        (first, second),
        (Admission::Joined(_), Admission::CodeGone) | (Admission::CodeGone, Admission::Joined(_))
    ));
    let roles: Vec<String> = sqlx::query_scalar("select workshop_role from profiles")
        .fetch_all(pool)
        .await?;
    assert_eq!(roles, ["admin"]);
    assert!(profiles::setup_code(pool).await?.is_none());
    Ok(())
}

#[tokio::test]
async fn standalone_invite_rechecks_issuer_and_only_creates_a_member() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    let admin = enroll(pool, "Ada", setup(pool).await?).await?;
    let invite = profiles::new_code();
    let pending = profiles::new_code();
    sqlx::query(
        "insert into join_codes(id,code_hash,kind,created_by,expires_at)
         values(gen_random_uuid(),$1,'invite',$2,now()+interval '7 days'),
               (gen_random_uuid(),$3,'invite',$2,now()+interval '7 days')",
    )
    .bind(profiles::code_hash(&invite))
    .bind(admin)
    .bind(profiles::code_hash(&pending))
    .execute(pool)
    .await?;
    let code = profiles::good_code(pool, &invite).await?.unwrap();
    let member = enroll(pool, "Grace", code).await?;
    let role: String = sqlx::query_scalar("select workshop_role from profiles where id=$1")
        .bind(member)
        .fetch_one(pool)
        .await?;
    assert_eq!(role, "member");
    assert!(profiles::good_code(pool, &invite).await?.is_none());
    // Simulate losing authority during a provider redirect even if the row remains.
    let guest = arrival(
        "Lin",
        Some(profiles::good_code(pool, &pending).await?.unwrap()),
    );
    sqlx::query("update profiles set suspended=true where id=$1")
        .bind(admin)
        .execute(pool)
        .await?;
    assert_eq!(profiles::admit(pool, &guest).await?, Admission::CodeGone);
    let ada = arrival("Ada", None);
    assert_eq!(profiles::admit(pool, &ada).await?, Admission::Linked(admin));
    assert!(matches!(
        profiles::linked_session(pool, admin, ada.issuer, ada.subject).await,
        Err(sqlx::Error::RowNotFound)
    ));
    Ok(())
}

#[tokio::test]
async fn standalone_admin_recovery_does_not_take_over_an_identity() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    let original = enroll(pool, "Ada", setup(pool).await?).await?;
    let ada = arrival("Ada", None);
    let link = profiles::linked_session(pool, original, ada.issuer, ada.subject).await?;
    let old = bootstrap::recovery_code(pool).await.unwrap();
    let new = bootstrap::recovery_code(pool).await.unwrap();
    assert!(profiles::good_code(pool, &old).await?.is_none());
    assert!(device_codes::good(pool, &new).await?.is_none());
    let code = profiles::good_code(pool, &new).await?.unwrap();
    assert_eq!(
        profiles::admit(pool, &arrival("Ada", Some(code))).await?,
        Admission::Linked(original)
    );
    let recovered = enroll(pool, "Grace", code).await?;
    assert_ne!(original, recovered);
    let role: String = sqlx::query_scalar("select workshop_role from profiles where id=$1")
        .bind(recovered)
        .fetch_one(pool)
        .await?;
    assert_eq!(role, "admin");
    assert_eq!(
        profiles::linked_session(pool, original, ada.issuer, ada.subject).await?,
        link
    );
    assert_eq!(
        profiles::admit(pool, &arrival("Lin", Some(code))).await?,
        Admission::CodeGone
    );
    Ok(())
}

async fn lock_owner(pool: &PgPool, owner: Uuid) -> sqlx::Result<PgTransaction<'_>> {
    let mut tx = pool.begin().await?;
    sqlx::query("select id from profiles where id=$1 and not suspended for update")
        .bind(owner)
        .fetch_one(&mut *tx)
        .await?;
    Ok(tx)
}

#[tokio::test]
async fn standalone_device_codes_are_short_lived_owner_only_and_single_use() -> sqlx::Result<()> {
    use device_codes::Kind::Device;

    let db = test_support::postgres().await;
    let pool = &db.pool;
    let owner = enroll(pool, "Ada", setup(pool).await?).await?;
    let mut tx = lock_owner(pool, owner).await?;
    let first = device_codes::make(&mut tx, Device, owner).await?;
    let second = device_codes::make(&mut tx, Device, owner).await?;
    let ten_minutes: bool = sqlx::query_scalar(
        "select $1::timestamptz between now() + interval '10 minutes'
            and clock_timestamp() + interval '10 minutes'",
    )
    .bind(first.expires_at.expect("device code must expire"))
    .fetch_one(&mut *tx)
    .await?;
    assert!(ten_minutes);
    tx.commit().await?;

    assert!(profiles::good_code(pool, &first.code).await?.is_none());
    let good = device_codes::good(pool, &first.code).await?.unwrap();
    assert_eq!(good.profile, owner);
    let mut tx = lock_owner(pool, owner).await?;
    assert_eq!(
        device_codes::use_up(&mut tx, good.id, Uuid::new_v4()).await?,
        None
    );
    assert_eq!(
        device_codes::use_up(&mut tx, good.id, owner).await?,
        Some(Device)
    );
    tx.commit().await?;
    assert!(device_codes::good(pool, &first.code).await?.is_none());

    let pending = device_codes::good(pool, &second.code).await?.unwrap();
    sqlx::query("update join_codes set expires_at=now()-interval '1 second' where id=$1")
        .bind(pending.id)
        .execute(pool)
        .await?;
    assert!(device_codes::good(pool, &second.code).await?.is_none());
    let mut tx = lock_owner(pool, owner).await?;
    assert_eq!(device_codes::use_up(&mut tx, good.id, owner).await?, None);
    assert_eq!(
        device_codes::use_up(&mut tx, pending.id, owner).await?,
        None
    );
    Ok(())
}

#[tokio::test]
async fn standalone_personal_recovery_rolls_back_with_failed_enrollment() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    let owner = enroll(pool, "Ada", setup(pool).await?).await?;
    let mut tx = lock_owner(pool, owner).await?;
    let backup = device_codes::make(&mut tx, device_codes::Kind::Recovery, owner).await?;
    tx.commit().await?;
    assert!(profiles::good_code(pool, &backup.code).await?.is_none());
    let good = device_codes::good(pool, &backup.code).await?.unwrap();
    assert_eq!(good.profile, owner);

    let mut tx = lock_owner(pool, owner).await?;
    assert_eq!(
        device_codes::use_up(&mut tx, good.id, owner).await?,
        Some(device_codes::Kind::Recovery)
    );
    assert_eq!(device_codes::use_up(&mut tx, good.id, owner).await?, None);
    tx.rollback().await?;
    assert_eq!(
        device_codes::good(pool, &backup.code).await?.unwrap().id,
        good.id
    );
    Ok(())
}
