use prism3d_contracts::host::source_bindings_v1::bind_source_bindings;

use super::*;

#[tokio::test]
async fn a_power_binding_probe_reveals_only_presence_for_its_grant_and_source() {
    let database = test_support::machines_database().await;
    let (grant, access) = bind_source_bindings();
    let (foreign, _) = bind_source_bindings();
    let port = power_source_bindings(database.pool.clone(), access);
    let source = Uuid::from_u128(1);
    let other = Uuid::from_u128(2);
    sqlx::query(
        "with printer as (
             insert into printers (id, name) values (gen_random_uuid(), 'Fixture printer') returning id
         )
         insert into printer_power_bindings (printer_id, revision, source_id, device_id, device_name, power)
         select id, gen_random_uuid(), $1, 'meter', 'Fixture meter', 'sensor.watts' from printer",
    )
    .bind(source)
    .execute(&database.pool)
    .await
    .unwrap();

    assert_eq!(
        port.binding_presence(&foreign, source.into()).await,
        Err(BindingReadError::Forbidden),
    );
    assert_eq!(
        port.binding_presence(&grant, source.into()).await,
        Ok(BindingPresence::Bound),
    );
    assert_eq!(
        port.binding_presence(&grant, other.into()).await,
        Ok(BindingPresence::Clear),
    );
}
