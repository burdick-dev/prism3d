//! Local identity storage for a fresh or previously inventory-only Filament database.

use filament_service::{MIGRATION_HISTORY, migrate_standalone};
use sqlx::PgPool;
use uuid::Uuid;

async fn joinable(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("select code_hash from workshop_joinable_codes order by code_hash")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn standalone_setup_and_invitations_depend_on_the_current_roster() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    migrate_standalone(pool).await.unwrap();
    let initial: (bool, i64, i64, i64) = sqlx::query_as(
        "select required, (select count(*) from profiles), (select count(*) from join_codes),
                (select count(*) from workshop_admin_bootstrap) from sign_in_policy",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(initial, (false, 0, 0, 0));
    sqlx::query(
        "insert into join_codes(id,code_hash,kind) values(gen_random_uuid(),'first','setup')",
    )
    .execute(pool)
    .await?;
    assert_eq!(joinable(pool).await, ["first"]);

    let (id, role, suspended, version, printers): (Uuid, String, bool, i64, Option<Vec<Uuid>>) =
        sqlx::query_as(
            "insert into profiles(id,name) values(gen_random_uuid(),'Ada')
             returning id, workshop_role, suspended, access_version, printer_ids",
        )
        .fetch_one(pool)
        .await?;
    assert_eq!(
        (role.as_str(), suspended, version, printers),
        ("member", false, 0, None)
    );
    sqlx::query(
        "insert into join_codes(id,code_hash,kind,created_by,expires_at) values
         (gen_random_uuid(),'active','invite',$1,now()+interval '1 hour'),
         (gen_random_uuid(),'expired','invite',$1,now()-interval '1 hour')",
    )
    .bind(id)
    .execute(pool)
    .await?;
    assert!(joinable(pool).await.is_empty());
    sqlx::query("update profiles set workshop_role='admin'")
        .execute(pool)
        .await?;
    assert_eq!(joinable(pool).await, ["active"]);
    sqlx::query("update profiles set suspended=true")
        .execute(pool)
        .await?;
    assert!(joinable(pool).await.is_empty());
    Ok(())
}

#[tokio::test]
async fn standalone_upgrade_rejects_foreign_profiles_and_preserves_stock() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    let mut baseline = sqlx::migrate!("./migrations/standalone");
    baseline.dangerous_set_table_name(MIGRATION_HISTORY);
    baseline.run_to(0, pool).await.unwrap();
    // A conflicting table must fail the identity migration, not adopt an unknown roster.
    sqlx::raw_sql(
        "insert into spools(id,remaining_weight_grams) values(gen_random_uuid(),700);
         create table profiles (unrelated text)",
    )
    .execute(pool)
    .await?;
    assert!(matches!(
        migrate_standalone(pool).await,
        Err(sqlx::migrate::MigrateError::ExecuteMigration(_, 33))
    ));
    let (version, rolled_back, code): (i64, bool, String) = sqlx::query_as(
        "select (select max(version) from _filament_migrations),
                to_regclass('sign_in_policy') is null, code from spools",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(version, 31);
    assert!(rolled_back);
    sqlx::query("alter table profiles rename to unrelated_profiles")
        .execute(pool)
        .await?;
    migrate_standalone(pool).await.unwrap();
    let upgraded: (String, i32, i64) = sqlx::query_as(
        "select code, remaining_weight_grams::int, (select count(*) from profiles) from spools",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(upgraded, (code, 700, 0));
    Ok(())
}

#[tokio::test]
async fn standalone_grants_and_credentials_survive_restart_not_removal() -> sqlx::Result<()> {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    migrate_standalone(pool).await.unwrap();
    sqlx::raw_sql(
        "update sign_in_policy set required=true;
         insert into profiles(id,name,workshop_role,access_version)
         values(gen_random_uuid(),'Ada','admin',3);
         insert into profile_sign_ins(profile_id,issuer,subject,provider_name)
         select id,'https://issuer.invalid','ada','Example' from profiles;
         insert into passkeys(id,profile_id,credential_id,credential,label)
         select gen_random_uuid(),id,'fixture','{}','Device' from profiles;
         insert into join_codes(id,code_hash,kind,created_by,for_profile)
         select gen_random_uuid(),'personal','recovery',id,id from profiles;",
    )
    .execute(pool)
    .await?;
    let link: Uuid = sqlx::query_scalar("select link_id from profile_sign_ins")
        .fetch_one(pool)
        .await?;
    migrate_standalone(pool).await.unwrap();
    let saved: (bool, String, i64, Uuid) = sqlx::query_as(
        "select required, p.workshop_role, p.access_version, s.link_id
         from profiles p join profile_sign_ins s on p.id=s.profile_id
         join passkeys k on k.profile_id=p.id join join_codes c on c.for_profile=p.id
         cross join sign_in_policy where c.kind='recovery'",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(saved, (true, "admin".into(), 3, link));
    sqlx::query("delete from profiles").execute(pool).await?;
    let remaining: i64 = sqlx::query_scalar(
        "select (select count(*) from profile_sign_ins) + (select count(*) from passkeys)
              + (select count(*) from join_codes)",
    )
    .fetch_one(pool)
    .await?;
    assert_eq!(remaining, 0);
    Ok(())
}
