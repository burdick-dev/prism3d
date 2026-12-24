//! Retained occupancy evidence the Machines owner commits with a changed slot report.

use sqlx::{
    PgConnection,
    types::chrono::{DateTime, Utc},
};
use uuid::Uuid;

pub(super) async fn write(
    db: &mut PgConnection,
    printer: Uuid,
    holder: &str,
    position: i32,
    tag: Option<&str>,
    observed_at: Option<DateTime<Utc>>,
) -> DateTime<Utc> {
    sqlx::query(
        "insert into printers (id, name, model, status) values ($1, 'H2D', 'H2D', 'standby') \
         on conflict (id) do nothing",
    )
    .bind(printer)
    .execute(&mut *db)
    .await
    .expect("printer");
    let unit = holder
        .strip_prefix("ams:")
        .map(|id| id.parse::<i32>().expect("unit"));
    sqlx::query_scalar(
        "insert into printer_positions (printer_id, holder, unit_id, unit_model, label, \
         position, loaded, material, color, brand, product, tag_kind, tag, seen_at) \
         values ($1, $2, $3, case when $3 is null then null else 'AMS 2 Pro' end, \
         case when $3 is null then 'External right' end, $4, true, 'PLA', '#C42F22', \
         'Bambu Lab', 'PLA Basic', case when $5::text is null then null else 'bambu_rfid' end, \
         $5, coalesce($6, now())) on conflict (printer_id, holder, position) do update set attached = true, \
         loaded = true, tag_kind = excluded.tag_kind, tag = excluded.tag, seen_at = excluded.seen_at \
         returning seen_at",
    )
    .bind(printer)
    .bind(holder)
    .bind(unit)
    .bind(position)
    .bind(tag)
    .bind(observed_at)
    .fetch_one(db)
    .await
    .expect("position")
}

pub(super) async fn record_tag(
    db: &mut PgConnection,
    printer: Uuid,
    holder: &str,
    position: i32,
    tag: &str,
    observed_at: DateTime<Utc>,
) {
    let fact = serde_json::json!({
        "Occupancy": {
            "id": Uuid::new_v4(),
            "location": { "machine": printer, "holder": holder, "serial": null, "slot": position },
            "observed_at": observed_at,
            "presence": { "Loaded": ["bambu_rfid", tag] }
        }
    });
    sqlx::query(
        "with advanced as (update machine_material_stream set tail = tail + 1
                            where singleton returning tail)
         insert into machine_material_changes (position, fact)
         select tail, $1 from advanced",
    )
    .bind(fact)
    .execute(db)
    .await
    .expect("retained occupancy");
}
