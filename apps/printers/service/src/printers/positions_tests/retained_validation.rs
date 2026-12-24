//! Deliberately damaged rows must not advance the retained materials feed.

use prism3d_contracts::machines::materials_v1::ReadError;

use super::*;

#[tokio::test]
async fn material_replay_never_advances_over_an_unknown_or_malformed_retained_fact() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let origin = reader.read_changes(&grant, None).await.unwrap().next();
    write(pool, printer, &positions_of(&report("PLA")))
        .await
        .unwrap();
    let original = reader.read_changes(&grant, Some(origin)).await.unwrap();
    let fact: serde_json::Value =
        sqlx::query_scalar("select fact from machine_material_changes where position = 1")
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query("update machine_material_changes set record_version = 2 where position = 1")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        reader.read_changes(&grant, Some(origin)).await.unwrap_err(),
        ReadError::UnsupportedRecordVersion(2)
    );
    for (pointer, bad) in [
        ("", serde_json::json!(42)),
        ("/Occupancy/location/holder", serde_json::json!(" ")),
        ("/Occupancy/location/serial", serde_json::json!(" ")),
    ] {
        let mut corrupt = fact.clone();
        *corrupt.pointer_mut(pointer).unwrap() = bad;
        replace_fact(pool, &corrupt).await;
        assert_eq!(
            reader.read_changes(&grant, Some(origin)).await.unwrap_err(),
            ReadError::InvalidHistory,
            "{pointer}",
        );
    }
    replace_fact(pool, &fact).await;
    assert_eq!(
        reader.read_changes(&grant, Some(origin)).await.unwrap(),
        original
    );
}

#[cfg(test)]
async fn replace_fact(pool: &sqlx::PgPool, fact: &serde_json::Value) {
    sqlx::query(
        "update machine_material_changes set record_version = 1, fact = $1 where position = 1",
    )
    .bind(fact)
    .execute(pool)
    .await
    .unwrap();
}
