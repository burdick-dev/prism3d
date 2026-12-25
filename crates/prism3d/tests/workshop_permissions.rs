//! Exercise the policy against verified sessions, not role headers or a UI.
mod common;
mod passkey_support;

use std::time::Duration;

use axum::http::{HeaderMap, header};
use passkey_support::{Authenticator, Browser, ada_in, call, grace_joins, setup_code};
use printer_service::database::Pool;
use prism3d::permissions::{self, Access, Action, Error, Grant, Job};
use reqwest::{Method, StatusCode};
use sea_query::{Expr, ExprTrait, LockType, Query};
use serde_json::{Value, json};
use sqlx::{ConnectOptions, PgPool};
use tokio::process::Command;
use uuid::Uuid;

fn headers(cookie: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, cookie.parse().unwrap());
    headers.insert("X-Prism3D-Role", "admin".parse().unwrap());
    headers.insert(
        "X-Prism3D-Profile",
        Uuid::new_v4().to_string().parse().unwrap(),
    );
    headers
}

async fn preview(app: &common::App, cookie: &str, status: StatusCode) -> Value {
    let response = common::client()
        .get(format!("{}/api/session/permissions", app.url))
        .headers(headers(cookie))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), status);
    if status == StatusCode::OK {
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        return response.json().await.unwrap();
    }
    Value::Null
}

fn id(value: &Value) -> Uuid {
    serde_json::from_value(value["profile"].clone()).unwrap()
}

async fn login(app: &common::App, key: &mut Authenticator) -> String {
    let mut browser = Browser::new(app);
    assert_eq!(browser.sign_in(key).await, StatusCode::NO_CONTENT);
    browser.session().unwrap()
}

#[tokio::test]
async fn open_admission_does_not_hide_an_unavailable_credential_store() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let check = |cookie: String| {
        common::client()
            .get(format!("{}/api/session/check", app.url))
            .headers(headers(&cookie))
            .send()
    };
    let ambiguous = format!("{ada}; {ada}");
    assert_eq!(
        check(ambiguous.clone()).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    sqlx::query("update sign_in_policy set required=false")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let duplicate = check(ambiguous).await.unwrap();
    assert_eq!(duplicate.status(), StatusCode::NO_CONTENT);
    assert_eq!(duplicate.headers()["x-prism3d-role"], "guest");
    assert!(!duplicate.headers().contains_key("x-prism3d-profile"));
    sqlx::query("alter table passkeys rename to unavailable_passkeys")
        .execute(&db.host_pool)
        .await
        .unwrap();
    let failed = check(ada).await.unwrap();
    assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!failed.headers().contains_key("x-prism3d-role"));
    assert!(!failed.headers().contains_key("x-prism3d-profile"));
}

#[tokio::test]
async fn session_decisions_and_private_workshop_data_are_not_reused_between_visitors() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    for path in [
        "session/check",
        "session/profile",
        "people",
        "sign-in-policy",
        "settings/home-assistant",
    ] {
        let reply = common::client()
            .get(format!("{}/api/{path}", app.url))
            .headers(headers(&ada))
            .send()
            .await
            .unwrap();
        assert!(reply.status().is_success(), "{path}");
        assert_eq!(
            reply
                .headers()
                .get(header::CACHE_CONTROL)
                .unwrap_or_else(|| panic!("{path}")),
            "private, no-store",
            "{path}"
        );
    }
}

#[tokio::test]
async fn only_admins_read_the_workshop_sign_in_configuration() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (grace, _, _) = grace_joins(&app, &ada).await;
    for path in ["sign-in-policy", "identity-providers"] {
        for (cookie, status) in [(&grace, 403), (&ada, 200)] {
            let reply = common::client()
                .get(format!("{}/api/{path}", app.url))
                .headers(headers(cookie))
                .send()
                .await
                .unwrap();
            assert_eq!(reply.status(), status);
        }
    }
}

#[tokio::test]
async fn the_proxy_gets_the_verified_role_in_either_mode_not_a_browser_header() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (grace, _, profile) = grace_joins(&app, &ada).await;
    let check = |path: &str, cookie: &str| {
        common::client()
            .get(format!("{}/api/session/{path}", app.url))
            .headers(headers(cookie))
            .send()
    };
    for required in [true, false] {
        sqlx::query("update sign_in_policy set required=$1")
            .bind(required)
            .execute(&db.host_pool)
            .await
            .unwrap();
        let guest = check("check", "").await.unwrap();
        assert_eq!(guest.status(), if required { 401 } else { 204 });
        assert!(!guest.headers().contains_key("x-prism3d-profile"));
        if !required {
            assert_eq!(guest.headers()["x-prism3d-role"], "guest");
        }
        for path in ["check", "profile"] {
            let member = check(path, &grace).await.unwrap();
            assert_eq!(member.headers()["x-prism3d-role"], "member");
            assert_eq!(member.headers()["x-prism3d-profile"], profile);
            assert_eq!(
                check(path, &ada).await.unwrap().headers()["x-prism3d-role"],
                "admin"
            );
        }
        assert_eq!(
            check("check?require_profile=true", &grace)
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            check("check?require_profile=true", &ada)
                .await
                .unwrap()
                .status(),
            if required { 204 } else { 403 }
        );
    }
}

#[tokio::test]
async fn only_an_admin_can_change_grants_and_stale_forms_never_overwrite_new_access() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (grace, mut key, profile) = grace_joins(&app, &ada).await;
    let admin = id(&preview(&app, &ada, StatusCode::OK).await).to_string();
    let change = |cookie: &str, target: &str, grant: Value| {
        common::client()
            .put(format!("{}/api/people/{target}/access", app.url))
            .headers(headers(cookie))
            .json(&grant)
            .send()
    };
    let promote = json!({"role":"admin","version":0});
    let suspend = json!({"role":"suspended","version":0});
    assert_eq!(
        change("", &profile, promote.clone())
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        change(&grace, &profile, promote.clone())
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        change(&ada, &admin, suspend.clone())
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        change(&ada, &profile, json!({"role":"member","version":0}))
            .await
            .unwrap()
            .status(),
        422
    );
    assert_eq!(change(&ada, &profile, promote).await.unwrap().status(), 204);
    preview(&app, &grace, StatusCode::UNAUTHORIZED).await;
    assert_eq!(change(&ada, &profile, suspend).await.unwrap().status(), 409);
    let fresh = login(&app, &mut key).await;
    assert_eq!(preview(&app, &fresh, StatusCode::OK).await["role"], "admin");
    let restrict = json!({"role":"member","version":1,"printer_ids":[]});
    assert_eq!(
        change(&ada, &profile, restrict).await.unwrap().status(),
        204
    );
    let restricted = login(&app, &mut key).await;
    assert_eq!(
        preview(&app, &restricted, StatusCode::OK).await["printer_ids"],
        json!([])
    );
    assert_eq!(
        change(&ada, &profile, json!({"role":"suspended","version":2}))
            .await
            .unwrap()
            .status(),
        204
    );
    preview(&app, &restricted, StatusCode::UNAUTHORIZED).await;
}

#[tokio::test]
async fn setup_and_invitation_choose_roles_and_guests_have_no_authority() {
    let db = common::database().await;
    let app = common::serve(&db).await;
    let fake = headers("prism3d_session=bad");
    let guest = permissions::current(&app.host, &fake)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(guest, Access::Guest);
    assert!(guest.allows(Action::ViewWorkshop));
    assert!(!guest.allows(Action::Administer));
    assert!(!guest.allows(Action::MaintainInventory));
    assert!(!guest.allows(Action::Submit));
    assert_eq!(
        preview(&app, "", StatusCode::OK).await,
        json!({"role":"guest"})
    );
    let mut browser = Browser::new(&app);
    let mut key = Authenticator::new(&browser.origin);
    let code = setup_code(&db).await;
    assert_eq!(
        browser.join(&mut key, &code, "Ada").await,
        StatusCode::NO_CONTENT
    );
    let ada = browser.session().unwrap();
    let setup = preview(&app, &ada, StatusCode::OK).await;
    assert_eq!(setup["role"], "admin");
    passkey_support::require_sign_in(&app, &ada).await;
    preview(&app, "", StatusCode::UNAUTHORIZED).await;
    let (grace, _, profile) = grace_joins(&app, &ada).await;
    let member = preview(&app, &grace, StatusCode::OK).await;
    assert_eq!(
        member,
        json!({"role":"member","profile":profile,"version":0,"printer_ids":null})
    );
    let actor = permissions::current(&app.host, &headers(&grace))
        .await
        .unwrap()
        .unwrap();
    assert!(actor.allows(Action::Submit));
    assert!(actor.allows(Action::MaintainInventory));
    assert!(actor.allows(Action::ManageRequest {
        submitter: id(&member)
    }));
    assert!(!actor.allows(Action::ManageRequest {
        submitter: id(&setup)
    }));
    let printer = Uuid::new_v4();
    assert!(actor.allows(Action::Operate {
        printer,
        job: Job::SubmittedBy(id(&member))
    }));
    assert!(!actor.allows(Action::Operate {
        printer,
        job: Job::SubmittedBy(id(&setup))
    }));
    assert!(!actor.allows(Action::Operate {
        printer,
        job: Job::Observed
    }));
    let admin = permissions::current(&app.host, &headers(&ada))
        .await
        .unwrap()
        .unwrap();
    assert!(admin.allows(Action::Operate {
        printer,
        job: Job::Observed
    }));
    assert!(admin.allows(Action::Personal(id(&setup))));
    assert!(!admin.allows(Action::Personal(id(&member))));
}

#[tokio::test]
async fn scoped_access_revokes_sessions_and_rechecks_the_actor_and_target_version() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (grace, mut key, profile) = grace_joins(&app, &ada).await;
    let target = Uuid::parse_str(&profile).unwrap();
    let actor = headers(&ada);
    let printer = Uuid::new_v4();
    assert!(matches!(
        permissions::change(&app.host, &headers(&grace), target, 0, Grant::Admin).await,
        Err(Error::Denied)
    ));
    let grant = Grant::Member(Some(vec![printer]));
    permissions::change(&app.host, &actor, target, 0, grant)
        .await
        .unwrap();
    preview(&app, &grace, StatusCode::UNAUTHORIZED).await;
    assert!(matches!(
        permissions::change(&app.host, &actor, target, 0, Grant::Admin).await,
        Err(Error::Conflict)
    ));
    let fresh = login(&app, &mut key).await;
    let access = permissions::current(&app.host, &headers(&fresh))
        .await
        .unwrap()
        .unwrap();
    assert!(access.allows(Action::Operate {
        printer,
        job: Job::Idle
    }));
    assert!(!access.allows(Action::Operate {
        printer: Uuid::new_v4(),
        job: Job::Idle
    }));
    permissions::change(&app.host, &actor, target, 1, Grant::Suspended)
        .await
        .unwrap();
    preview(&app, &fresh, StatusCode::UNAUTHORIZED).await;
    let mut suspended = Browser::new(&app);
    assert_eq!(suspended.sign_in(&mut key).await, StatusCode::FORBIDDEN);
    permissions::change(&app.host, &actor, target, 2, Grant::Member(Some(vec![])))
        .await
        .unwrap();
    preview(&app, &fresh, StatusCode::UNAUTHORIZED).await;
    let session = login(&app, &mut key).await;
    let restored = preview(&app, &session, StatusCode::OK).await;
    assert_eq!(restored["printer_ids"], json!([]));
    assert_eq!(restored["version"], 3);
}

#[tokio::test]
async fn two_simultaneous_self_demotions_preserve_one_usable_admin() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let a = id(&preview(&app, &ada, StatusCode::OK).await);
    let (_, mut key, profile) = grace_joins(&app, &ada).await;
    let b = Uuid::parse_str(&profile).unwrap();
    let remove = format!("/api/people/{a}");
    assert_eq!(
        call(&app, &ada, Method::DELETE, &remove, None).await.0,
        StatusCode::CONFLICT
    );
    let first = headers(&ada);
    assert!(matches!(
        permissions::change(&app.host, &first, a, 0, Grant::Suspended).await,
        Err(Error::LastAdmin)
    ));
    permissions::change(&app.host, &first, b, 0, Grant::Admin)
        .await
        .unwrap();
    let grace = login(&app, &mut key).await;
    let second = headers(&grace);
    let (one, two) = tokio::join!(
        permissions::change(&app.host, &first, a, 0, Grant::Member(None)),
        permissions::change(&app.host, &second, b, 1, Grant::Member(None))
    );
    assert!(matches!(
        (one, two),
        (Ok(()), Err(Error::LastAdmin)) | (Err(Error::LastAdmin), Ok(()))
    ));
    assert_eq!(admins(&db.host_pool).await.len(), 1);
}

#[tokio::test]
async fn a_machines_delete_holds_its_host_grant_until_the_write_finishes() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (grace, mut key, profile) = grace_joins(&app, &ada).await;
    let profile = Uuid::parse_str(&profile).unwrap();
    permissions::change(&app.host, &headers(&ada), profile, 0, Grant::Admin)
        .await
        .unwrap();
    preview(&app, &grace, StatusCode::UNAUTHORIZED).await;
    let grace = login(&app, &mut key).await;
    let printer = registered_printer(&db.pool).await;
    let mut gate = db.pool.begin().await.unwrap();
    let blocker = if db.pool.postgres().is_some() {
        let lock = Query::select()
            .column("id")
            .expr(Expr::cust("pg_backend_pid()"))
            .from("printers")
            .and_where(Expr::col("id").eq(printer))
            .lock(LockType::Update)
            .take();
        let (locked, pid): (Uuid, i32) =
            printer_service::query_tx!(&mut gate, lock, query_as_with, fetch_one).unwrap();
        assert_eq!(locked, printer);
        Some(pid)
    } else {
        None
    };

    let mut deletion = tokio::spawn(delete_printer(app.clone(), grace.clone(), printer));
    let grant = tokio::select! {
        result = &mut deletion => panic!("deletion finished before Machines unlocked: {result:?}"),
        pid = wait_for_delete_fence(&db, blocker) => pid,
    };
    let mut demotion = tokio::spawn({
        let host = app.host.clone();
        async move { permissions::change(&host, &headers(&ada), profile, 1, Grant::Member(None)).await }
    });
    tokio::select! {
        result = &mut deletion => panic!("deletion finished with Machines locked: {result:?}"),
        result = &mut demotion => panic!("demotion finished with Machines locked: {result:?}"),
        () = wait_for_lock(&db.host_pool, grant) => {}
    }
    gate.commit().await.unwrap();

    assert_eq!(deletion.await.unwrap(), StatusCode::NO_CONTENT);
    demotion.await.unwrap().unwrap();
    assert!(!printer_is_registered(&db.pool, printer).await);
    assert_eq!(
        delete_printer(app, grace, printer).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_machines_delete_waiting_on_its_host_credential_is_refused_after_revocation() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let profile = id(&preview(&app, &ada, StatusCode::OK).await);
    let printer = registered_printer(&db.pool).await;
    let mut gate = db.host_pool.begin().await.unwrap();
    let blocker =
        sqlx::query_scalar("select pg_backend_pid() from passkeys where profile_id=$1 for update")
            .bind(profile)
            .fetch_one(&mut *gate)
            .await
            .unwrap();

    let deletion = tokio::spawn(delete_printer(app, ada, printer));
    wait_for_lock(&db.host_pool, blocker).await;
    sqlx::query("delete from passkeys where profile_id=$1")
        .bind(profile)
        .execute(&mut *gate)
        .await
        .unwrap();
    gate.commit().await.unwrap();

    assert_eq!(deletion.await.unwrap(), StatusCode::FORBIDDEN);
    assert!(printer_is_registered(&db.pool, printer).await);
}

async fn registered_printer(pool: &Pool) -> Uuid {
    let printer = Uuid::new_v4();
    crate::machines_sql!(
        pool,
        sqlx::query(
            "insert into printers(id,name,address) values($1,'Retiring','http://127.0.0.1:9')"
        )
        .bind(printer),
        execute
    )
    .unwrap();
    printer
}

async fn delete_printer(app: common::App, cookie: String, printer: Uuid) -> StatusCode {
    call(
        &app,
        &cookie,
        Method::DELETE,
        &format!("/api/printers/{printer}"),
        None,
    )
    .await
    .0
}

async fn printer_is_registered(pool: &Pool, printer: Uuid) -> bool {
    crate::machines_sql!(
        pool,
        sqlx::query_scalar(
            "select exists(select 1 from printers where id=$1 and address is not null)"
        )
        .bind(printer),
        fetch_one
    )
    .unwrap()
}

async fn wait_for_delete_fence(db: &common::Database, blocker: Option<i32>) -> i32 {
    if let Some(pid) = blocker {
        wait_for_lock(db.pool.postgres().unwrap(), pid).await;
    }

    // Admission also briefly locks the profile. Only the write fence holds both
    // profile and passkey locks in one transaction while waiting on Machines.
    // This is observable on Host even when Machines uses SQLite.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(pid) = sqlx::query_scalar(
                "select a.pid from pg_stat_activity a join pg_locks l on l.pid=a.pid
                 where a.datname=current_database() and a.state='idle in transaction'
                   and l.granted and l.mode='RowShareLock'
                   and l.relation in ('profiles'::regclass, 'passkeys'::regclass)
                 group by a.pid having count(distinct l.relation)=2",
            )
            .fetch_optional(&db.host_pool)
            .await
            .unwrap()
            {
                return pid;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("deletion holds its Host grant while Machines is locked")
}

async fn wait_for_lock(pool: &PgPool, blocker: i32) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>(
            "select exists(select from pg_stat_activity
             where datname=current_database() and wait_event_type='Lock'
               and $1 = any(pg_blocking_pids(pid)))",
        )
        .bind(blocker)
        .fetch_one(pool)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the operation waits in its owner's database");
}

#[tokio::test]
async fn demotion_during_enrollment_withdraws_invites_and_device_codes() {
    let db = common::database().await;
    let (app, _, ada) = ada_in(&db).await;
    let (_, mut key, profile) = grace_joins(&app, &ada).await;
    let target = profile.parse().unwrap();
    let actor = headers(&ada);
    permissions::change(&app.host, &actor, target, 0, Grant::Admin)
        .await
        .unwrap();
    let grace = login(&app, &mut key).await;
    let mut invite = Browser::new(&app);
    let mut device = Browser::new(&app);
    let mut joining = Authenticator::new(&invite.origin);
    let mut adding = Authenticator::new(&device.origin);
    let (_, invitation) = call(&app, &grace, Method::POST, "/api/people/invites", None).await;
    let (_, code) = call(&app, &grace, Method::POST, "/api/people/device-code", None).await;
    let (_, join_options) = invite
        .post(
            "/login/passkey/join/options",
            &json!({"code":invitation["code"],"name":"Another"}),
        )
        .await;
    let (_, add_options) = device
        .post("/login/passkey/add/options", &json!({"code":code["code"]}))
        .await;

    permissions::change(&app.host, &actor, target, 1, Grant::Member(None))
        .await
        .unwrap();
    let registration = json!({"credential":joining.create(&join_options)});
    let addition = json!({"credential":adding.create(&add_options)});
    assert_eq!(
        invite.post("/login/passkey/join", &registration).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        device.post("/login/passkey/add", &addition).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        permissions::roster(&db.host_store()).await.unwrap().len(),
        2
    );
    let after = login(&app, &mut key).await;
    assert_eq!(
        preview(&app, &after, StatusCode::OK).await["role"],
        "member"
    );
}

async fn admins(pool: &PgPool) -> Vec<Uuid> {
    sqlx::query_scalar("select id from profiles where workshop_role='admin' and not suspended")
        .fetch_all(pool)
        .await
        .unwrap()
}

fn permissions_command(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_prism3d"));
    cmd.env_clear()
        .env("RUST_LOG", "off")
        .arg("permissions")
        .args(args);
    if let Some(path) = std::env::var_os("LLVM_PROFILE_FILE") {
        cmd.env("LLVM_PROFILE_FILE", path);
    }
    cmd
}

async fn command(host_pool: &PgPool, args: &[&str]) -> std::process::Output {
    permissions_command(args)
        .env(
            "DATABASE_URL",
            host_pool.connect_options().to_url_lossy().as_str(),
        )
        .output()
        .await
        .unwrap()
}

#[tokio::test]
async fn deployment_permissions_lists_only_profiles_from_the_host_store() {
    let db = common::database().await;
    let profile = common::add_profile(&db.host_pool, "Mira").await;
    let listed = command(&db.host_pool, &["list"]).await;
    assert!(listed.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&listed.stdout).unwrap(),
        json!([{"id": profile, "name": "Mira", "workshop_role": "member",
                "suspended": false, "printer_ids": null, "nominated": false}]),
    );

    let wrong_owner = match &db.pool {
        Pool::Postgres(pool) => command(pool, &["list"]).await,
        Pool::Sqlite(pool) => permissions_command(&["list"])
            .env(
                "PRISM3D_HOST_SQLITE_PATH",
                pool.connect_options().get_filename(),
            )
            .output()
            .await
            .unwrap(),
    };
    assert_eq!(wrong_owner.status.code(), Some(1));
    assert!(wrong_owner.stdout.is_empty());
}

#[tokio::test]
async fn deployment_nomination_does_not_turn_a_fresh_member_into_an_admin() {
    let db = common::database().await;
    let profile = common::add_profile(&db.host_pool, "Mira").await;
    let nominated = command(&db.host_pool, &["nominate", &profile.to_string()]).await;
    assert_eq!(nominated.status.code(), Some(1));
    let nomination: Option<Uuid> =
        sqlx::query_scalar("select nominee from workshop_admin_bootstrap where singleton")
            .fetch_optional(&db.host_pool)
            .await
            .unwrap()
            .flatten();
    assert_eq!(nomination, None);
    assert!(admins(&db.host_pool).await.is_empty());
}

#[tokio::test]
async fn deployment_nomination_records_the_selection_without_granting_access() {
    let host = test_support::host_database().await;
    let profile = common::add_profile(&host.pool, "Mira").await;
    sqlx::query("insert into workshop_admin_bootstrap (roster) values ('{}')")
        .execute(&host.pool)
        .await
        .unwrap();
    let nominated = command(&host.pool, &["nominate", &profile.to_string()]).await;
    assert_eq!(nominated.status.code(), Some(0));
    let (saved, roster): (Uuid, Vec<Uuid>) =
        sqlx::query_as("select nominee, roster from workshop_admin_bootstrap")
            .fetch_one(&host.pool)
            .await
            .unwrap();
    assert_eq!((saved, roster), (profile, vec![profile]));
    assert!(admins(&host.pool).await.is_empty());
}

#[tokio::test]
async fn deployment_permissions_does_not_guess_an_unknown_command() {
    let host = test_support::host_database().await;
    let rejected = command(&host.pool, &["recover"]).await;
    assert_eq!(rejected.status.code(), Some(1));
    let codes: i64 = sqlx::query_scalar("select count(*) from join_codes")
        .fetch_one(&host.pool)
        .await
        .unwrap();
    assert_eq!(codes, 0);
}

#[tokio::test]
async fn deployment_recovery_only_creates_a_new_admin_once() {
    let db = common::database().await;
    assert!(
        !command(&db.host_pool, &["recover-admin"])
            .await
            .status
            .success()
    );
    let existing = common::add_profile(&db.host_pool, "Old").await;
    let old = command(&db.host_pool, &["recover-admin"]).await;
    let new = command(&db.host_pool, &["recover-admin"]).await;
    assert!(old.status.success() && new.status.success());
    let app = common::serve(&db).await;
    let mut browser = Browser::new(&app);
    let mut key = Authenticator::new(&browser.origin);
    let expired = std::str::from_utf8(&old.stdout).unwrap().trim();
    assert_eq!(
        browser.join(&mut key, expired, "Wrong").await,
        StatusCode::CONFLICT
    );
    let code = std::str::from_utf8(&new.stdout).unwrap().trim();
    assert_eq!(browser.add(&mut key, code).await, StatusCode::CONFLICT);
    assert_eq!(
        browser.join(&mut key, code, "New").await,
        StatusCode::NO_CONTENT
    );
    let admin = preview(&app, &browser.session().unwrap(), StatusCode::OK).await;
    assert_eq!(admin["role"], "admin");
    assert_ne!(id(&admin), existing);
    assert_eq!(admins(&db.host_pool).await, [id(&admin)]);
    assert_eq!(
        browser.join(&mut key, code, "Again").await,
        StatusCode::CONFLICT
    );
}
