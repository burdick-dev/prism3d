//! Host enrollment and persistence without starting an installed app.

#[path = "support/database.rs"]
mod support;

use chrono::{DateTime, Duration, Utc};
use prism3d_host::{HostPool, HostTransaction};
use prism3d_host_db::{clock, query_pool, query_tx};
use prism3d_identity::profiles::{self, Admission, Arrival};
use prism3d_identity::{PermissionError, bootstrap, device_codes};
use sea_query::{Expr, ExprTrait, LockType, Query};
use support::{close, database, fixture_query};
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

async fn setup(pool: &HostPool) -> sqlx::Result<Uuid> {
    let code = profiles::setup_code(pool).await?.expect("empty roster");
    Ok(profiles::good_code(pool, &code).await?.expect("setup"))
}

async fn enroll(pool: &HostPool, subject: &str, code: Uuid) -> sqlx::Result<Uuid> {
    let Admission::Joined(id) = profiles::admit(pool, &arrival(subject, Some(code))).await? else {
        panic!("expected a new profile");
    };
    Ok(id)
}

#[tokio::test]
async fn setup_has_one_winner_even_with_two_verified_accounts() -> sqlx::Result<()> {
    let database = database().await;
    let pool = &database.pool;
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
    let roles: Vec<String> = fixture_query!(
        pool,
        query_scalar,
        fetch_all,
        "select workshop_role from profiles"
    )?;
    assert_eq!(roles, ["admin"]);
    assert!(profiles::setup_code(pool).await?.is_none());
    Ok(())
}

async fn invite(
    pool: &HostPool,
    admin: Uuid,
    hash: &str,
    expires_at: DateTime<Utc>,
) -> sqlx::Result<()> {
    let statement = Query::insert()
        .into_table("join_codes")
        .columns(["id", "code_hash", "kind", "created_by", "expires_at"])
        .values_panic([
            Uuid::new_v4().into(),
            hash.into(),
            "invite".into(),
            admin.into(),
            expires_at.into(),
        ])
        .take();
    query_pool!(pool, statement, query_with, execute).map(drop)
}

async fn role(pool: &HostPool, profile: Uuid) -> sqlx::Result<String> {
    fixture_query!(
        pool,
        query_scalar,
        fetch_one,
        "select workshop_role from profiles where id=$1",
        profile,
    )
}

#[tokio::test]
async fn invitation_rechecks_issuer_and_only_creates_a_member() -> sqlx::Result<()> {
    let database = database().await;
    let pool = &database.pool;
    let admin = enroll(pool, "Ada", setup(pool).await?).await?;
    let first = profiles::new_code();
    let pending = profiles::new_code();
    let valid = Utc::now() + Duration::days(7);
    invite(pool, admin, &profiles::code_hash(&first), valid).await?;
    invite(pool, admin, &profiles::code_hash(&pending), valid).await?;
    let code = profiles::good_code(pool, &first).await?.unwrap();
    let member = enroll(pool, "Grace", code).await?;
    assert_eq!(role(pool, member).await?, "member");
    assert!(profiles::good_code(pool, &first).await?.is_none());
    // Losing authority during a provider redirect also invalidates left-behind invitations.
    let guest = arrival(
        "Lin",
        Some(profiles::good_code(pool, &pending).await?.unwrap()),
    );
    fixture_query!(
        execute,
        pool,
        "update profiles set suspended=true where id=$1",
        admin
    )?;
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
async fn admin_recovery_does_not_take_over_an_identity() -> sqlx::Result<()> {
    let database = database().await;
    let pool = &database.pool;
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
    assert_eq!(role(pool, recovered).await?, "admin");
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

async fn lock_owner(pool: &HostPool, owner: Uuid) -> sqlx::Result<HostTransaction<'static>> {
    let mut tx = pool.begin().await?;
    let statement = Query::select()
        .column("id")
        .from("profiles")
        .and_where(Expr::col("id").eq(owner))
        .and_where(Expr::col("suspended").not())
        .lock(LockType::Update)
        .take();
    let _: Uuid = query_tx!(&mut tx, statement, query_scalar_with, fetch_one)?;
    Ok(tx)
}

#[tokio::test]
async fn device_codes_are_short_lived_owner_only_and_single_use() -> sqlx::Result<()> {
    use device_codes::Kind::Device;

    let database = database().await;
    let pool = &database.pool;
    let owner = enroll(pool, "Ada", setup(pool).await?).await?;
    let mut tx = lock_owner(pool, owner).await?;
    let first = device_codes::make(&mut tx, Device, owner).await?;
    let second = device_codes::make(&mut tx, Device, owner).await?;
    let statement = Query::select()
        .expr(tx.now())
        .expr(clock(tx.engine()))
        .take();
    let (start, end): (DateTime<Utc>, DateTime<Utc>) =
        query_tx!(&mut tx, statement, query_as_with, fetch_one)?;
    let lifetime = Duration::minutes(10);
    let expires = first.expires_at.expect("device code must expire");
    // SQLite's SQL wall clock has millisecond precision; the transaction value
    // and bound instants retain microseconds.
    let precision = Duration::milliseconds(1);
    assert!((start + lifetime - precision..=end + lifetime + precision).contains(&expires));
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
    let statement = Query::update()
        .table("join_codes")
        .value("expires_at", Utc::now() - Duration::seconds(1))
        .and_where(Expr::col("id").eq(pending.id))
        .take();
    query_pool!(pool, statement, query_with, execute)?;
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
async fn personal_recovery_rolls_back_with_failed_enrollment() -> sqlx::Result<()> {
    let database = database().await;
    let pool = &database.pool;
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

#[tokio::test]
async fn setup_and_invitations_depend_on_the_current_roster() -> sqlx::Result<()> {
    let database = database().await;
    let pool = &database.pool;
    let initial: (bool, i64, i64, i64) = fixture_query!(
        pool,
        query_as,
        fetch_one,
        "select required, (select count(*) from profiles), (select count(*) from join_codes),
                (select count(*) from workshop_admin_bootstrap) from sign_in_policy",
    )?;
    assert_eq!(initial, (false, 0, 0, 0));
    fixture_query!(
        execute,
        pool,
        "insert into join_codes(id,code_hash,kind) values($1,'first','setup')",
        Uuid::new_v4(),
    )?;
    assert_eq!(joinable(pool).await?, ["first"]);
    let id = Uuid::new_v4();
    let (role, suspended, version, all_printers): (String, bool, i64, bool) = fixture_query!(
        pool,
        query_as,
        fetch_one,
        "insert into profiles (id,name) values($1,'Ada')
         returning workshop_role, suspended, access_version, printer_ids is null",
        id,
    )?;
    assert_eq!(
        (role.as_str(), suspended, version, all_printers),
        ("member", false, 0, true)
    );
    let now = Utc::now();
    invite(pool, id, "active", now + Duration::hours(1)).await?;
    invite(pool, id, "expired", now - Duration::hours(1)).await?;
    assert!(joinable(pool).await?.is_empty());
    fixture_query!(execute, pool, "update profiles set workshop_role='admin'")?;
    assert_eq!(joinable(pool).await?, ["active"]);
    fixture_query!(execute, pool, "update profiles set suspended=true")?;
    assert!(joinable(pool).await?.is_empty());
    Ok(())
}

async fn joinable(pool: &HostPool) -> sqlx::Result<Vec<String>> {
    fixture_query!(
        pool,
        query_scalar,
        fetch_all,
        "select code_hash from workshop_joinable_codes order by code_hash",
    )
}

#[tokio::test]
async fn grants_and_credentials_survive_restart_not_removal() -> sqlx::Result<()> {
    let database = database().await;
    let pool = &database.pool;
    let profile = enroll(pool, "Ada", setup(pool).await?).await?;
    let ada = arrival("Ada", None);
    let (link, _) = profiles::linked_session(pool, profile, ada.issuer, ada.subject).await?;
    let mut tx = lock_owner(pool, profile).await?;
    device_codes::make(&mut tx, device_codes::Kind::Recovery, profile).await?;
    tx.commit().await?;
    fixture_query!(execute, pool, "update sign_in_policy set required=true")?;
    fixture_query!(
        execute,
        pool,
        "update profiles set access_version=3 where id=$1",
        profile
    )?;
    fixture_query!(
        execute,
        pool,
        "insert into passkeys(id,profile_id,credential_id,credential,label)
         values($1,$2,$3,'{}','Device')",
        Uuid::new_v4(),
        profile,
        &[1_u8][..],
    )?;

    close(pool).await;
    let path = database.sqlite_path().unwrap_or_default();
    let reopened = HostPool::connect_existing(database.postgres_url(), &path).await?;
    prism3d_host::migrate(&reopened).await.unwrap();
    let saved: (bool, String, i64, Uuid) = fixture_query!(
        &reopened,
        query_as,
        fetch_one,
        "select required, p.workshop_role, p.access_version, s.link_id
         from profiles p join profile_sign_ins s on p.id=s.profile_id
         join passkeys k on k.profile_id=p.id join join_codes c on c.for_profile=p.id
         cross join sign_in_policy where c.kind='recovery'",
    )?;
    assert_eq!(saved, (true, "admin".into(), 3, link));
    fixture_query!(execute, &reopened, "delete from profiles")?;
    let remaining: i64 = fixture_query!(
        &reopened,
        query_scalar,
        fetch_one,
        "select (select count(*) from profile_sign_ins) + (select count(*) from passkeys)
              + (select count(*) from join_codes)",
    )?;
    assert_eq!(remaining, 0);
    Ok(())
}
