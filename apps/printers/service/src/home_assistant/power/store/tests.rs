use prism3d_contracts::host::source_bindings_v1::bind_source_bindings;

use super::*;
use crate::home_assistant::power::Slots;
use crate::test_database::Database;

const SOURCE: Uuid = Uuid::from_u128(1);
const OTHER_SOURCE: Uuid = Uuid::from_u128(2);
const PRINTER: Uuid = Uuid::from_u128(3);
const OTHER_PRINTER: Uuid = Uuid::from_u128(4);
const REVISION: Uuid = Uuid::from_u128(5);
const NEW_REVISION: Uuid = Uuid::from_u128(6);
const SWITCH: &str = "switch.outlet";

fn binding(printer_id: Uuid) -> Binding {
    Binding {
        printer_id,
        revision: REVISION,
        device_id: "meter".to_owned(),
        device_name: "Fixture meter".to_owned(),
        entities: Slots {
            plug_state: Some(SWITCH.to_owned()),
            power: Some("sensor.watts".to_owned()),
            energy: None,
        },
    }
}

async fn insert_printer(pool: &Pool, printer_id: Uuid) {
    let insert = Query::insert()
        .into_table("printers")
        .columns(["id", "name"])
        .values_panic([printer_id.into(), "Fixture printer".into()])
        .take();
    query_pool!(pool, insert, query_with, execute).expect("insert fixture printer");
}

#[tokio::test]
async fn a_power_binding_probe_reveals_only_committed_presence_for_its_grant_and_source() {
    let database = Database::new().await;
    let source = SOURCE.into();
    let (grant, access) = bind_source_bindings();
    let (foreign, _) = bind_source_bindings();
    let port = power_source_bindings(database.pool.clone(), access);
    insert_printer(&database.pool, PRINTER).await;
    let pending = stage(&database.pool, source, &binding(PRINTER), None)
        .await
        .unwrap();

    assert_eq!(
        port.binding_presence(&grant, source).await,
        Ok(BindingPresence::Clear),
    );
    pending.commit().await.unwrap();
    assert_eq!(
        port.binding_presence(&foreign, source).await,
        Err(BindingReadError::Forbidden),
    );
    assert_eq!(
        port.binding_presence(&grant, source).await,
        Ok(BindingPresence::Bound),
    );
    assert_eq!(
        port.binding_presence(&grant, OTHER_SOURCE.into()).await,
        Ok(BindingPresence::Clear),
    );
}

#[tokio::test]
async fn an_assignment_to_a_missing_printer_reports_that_it_is_missing() {
    let db = Database::new().await;
    assert!(matches!(
        stage(&db.pool, SOURCE.into(), &binding(PRINTER), None).await,
        Err(SaveError::PrinterMissing),
    ));
}

#[tokio::test]
async fn stale_remove_and_switch_confirmations_do_not_match_a_newer_binding() {
    let db = Database::new().await;
    let source = SOURCE.into();
    insert_printer(&db.pool, PRINTER).await;
    let mut saved = binding(PRINTER);
    stage(&db.pool, source, &saved, None)
        .await
        .unwrap()
        .commit()
        .await
        .unwrap();
    saved.revision = NEW_REVISION;
    stage(&db.pool, source, &saved, Some(REVISION))
        .await
        .unwrap()
        .commit()
        .await
        .unwrap();

    let mut tx = begin_guarded(&db.pool).await.unwrap();
    lock_outlet(&mut tx, source, SWITCH).await.unwrap();
    assert!(
        !lock_binding(&mut tx, PRINTER, REVISION, source)
            .await
            .unwrap()
    );
    assert!(
        !lock_binding(&mut tx, PRINTER, NEW_REVISION, OTHER_SOURCE.into())
            .await
            .unwrap()
    );
    assert!(!detach(&mut tx, PRINTER, REVISION).await.unwrap());
    tx.commit().await.unwrap();

    let current = switch_at_revision(&db.pool, PRINTER, NEW_REVISION, source)
        .await
        .expect("read current binding")
        .expect("stale removal didn't delete the binding");
    assert_eq!(current.device_id, "meter");
    assert_eq!(current.plug_state.as_deref(), Some(SWITCH));
}

#[tokio::test]
async fn sqlite_refuses_a_competing_assignment_while_the_switch_holds_its_reservation() {
    let db = Database::new().await;
    let Pool::Sqlite(sqlite) = &db.pool else {
        return; // PostgreSQL's per-outlet locks are covered by the composed power-control suite.
    };
    let source = SOURCE.into();
    insert_printer(&db.pool, PRINTER).await;
    insert_printer(&db.pool, OTHER_PRINTER).await;
    stage(&db.pool, source, &binding(PRINTER), None)
        .await
        .unwrap()
        .commit()
        .await
        .unwrap();

    // Make a competing writer report contention immediately instead of waiting for a clock.
    let options = sqlite
        .connect_options()
        .as_ref()
        .clone()
        .busy_timeout(Duration::ZERO);
    let contender = Pool::Sqlite(sqlx::SqlitePool::connect_with(options).await.unwrap());
    let mut command = begin_guarded(&db.pool).await.unwrap();
    lock_outlet(&mut command, source, SWITCH).await.unwrap();
    assert!(
        !has_other_owner(&mut command, source, SWITCH, PRINTER)
            .await
            .unwrap()
    );
    assert!(
        lock_binding(&mut command, PRINTER, REVISION, source)
            .await
            .unwrap()
    );
    let blocked = stage(&contender, source, &binding(OTHER_PRINTER), None).await;
    assert!(matches!(
        blocked,
        Err(SaveError::Database(sqlx::Error::Database(ref error)))
            if error.code().as_deref() == Some("5") // SQLITE_BUSY
    ));
    command.rollback().await.unwrap();
    stage(&contender, source, &binding(OTHER_PRINTER), None)
        .await
        .unwrap()
        .commit()
        .await
        .unwrap();

    let mut fresh = begin_guarded(&db.pool).await.unwrap();
    lock_outlet(&mut fresh, source, SWITCH).await.unwrap();
    assert!(
        has_other_owner(&mut fresh, source, SWITCH, PRINTER)
            .await
            .unwrap()
    );
}
