//! Fixture for already committed Machines material facts. Current slot rows alone are not facts.

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json};
use uuid::Uuid;

// The private payload read by `printer_service::MaterialsPort` (migration 0070).
#[derive(Clone, Copy, Serialize)]
pub(super) struct Location<'a> {
    pub machine: Uuid,
    pub holder: &'a str,
    pub serial: Option<&'a str>,
    pub slot: i32,
}

#[derive(Serialize)]
pub(super) enum Presence<'a> {
    Detached,
    Empty,
    Loaded(Option<(&'static str, &'a str)>),
}

pub(super) fn rfid(tag: &str) -> (&'static str, &str) {
    ("bambu_rfid", tag)
}

pub(super) fn occupancy(
    location: Location<'_>,
    observed_at: DateTime<Utc>,
    presence: Presence<'_>,
) -> Value {
    json!({ "Occupancy": { "id": Uuid::new_v4(), "location": location, "observed_at": observed_at,
                         "presence": presence } })
}

pub(super) struct DryingSpot<'a> {
    pub id: Uuid,
    pub run: Uuid,
    pub location: Location<'a>,
    pub unit_name: &'a str,
    pub tag: Option<&'a str>,
    pub present_from: DateTime<Utc>,
}

impl DryingSpot<'_> {
    pub(super) fn fact(
        &self,
        revision: u32,
        present_until: Option<DateTime<Utc>>,
        target: Option<i32>,
    ) -> Value {
        json!({ "Drying": {
            "id": self.id, "revision": revision, "run": self.run, "location": self.location,
            "unit_name": self.unit_name, "tag": self.tag.map(rfid),
            "present_from": self.present_from, "present_until": present_until,
            "uncertain": false, "target": target
        } })
    }
}

/// Use the database's observation clock after the fixture's preceding writes have committed.
pub(super) async fn observed(pool: &PgPool) -> DateTime<Utc> {
    sqlx::query_scalar("select clock_timestamp()")
        .fetch_one(pool)
        .await
        .expect("observation time")
}

pub(super) async fn append(machines: &PgPool, facts: &[Value]) {
    // Keep allocation and facts in the same commit, including when a test publishes a page at once.
    sqlx::query(
        "with stream as (
             update machine_material_stream set tail = tail + jsonb_array_length($1)
             where singleton returning tail
         )
         insert into machine_material_changes (position, fact)
         select tail - jsonb_array_length($1) + n, fact
         from stream cross join jsonb_array_elements($1) with ordinality as input(fact, n)",
    )
    .bind(Json(facts))
    .execute(machines)
    .await
    .expect("commit material facts");
}
