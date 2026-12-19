//! Writing a spool's history (#123 step 5.3), and the spool a change works on, held until the
//! change is stored so two changes to one spool cannot interleave.

use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

use crate::Failure;

pub type Change<'a> = Transaction<'a, Postgres>;

/// Adds one change to the spool's history.
pub async fn record(
    change: &mut Change<'_>,
    spool: Uuid,
    kind: &str,
    detail: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query("insert into spool_events (id, spool_id, kind, detail) values ($1, $2, $3, $4)")
        .bind(Uuid::new_v4())
        .bind(spool)
        .bind(kind)
        .bind(detail)
        .execute(&mut **change)
        .await?;
    Ok(())
}

/// The spool a change works on, as it is before the change.
#[derive(Debug, sqlx::FromRow)]
pub struct Current {
    pub id: Uuid,
    pub remaining: Decimal,
    pub bought_as: String,
    pub own_spool: Option<Decimal>,
    pub reusable_id: Option<Uuid>,
    pub reusable_name: Option<String>,
    pub reusable_grams: Option<Decimal>,
    pub archived: bool,
    pub removed: bool,
    pub starting: Decimal,
    pub on_order: bool,
}

impl Current {
    /// The empty weight of what the filament sits on; 0 for a refill with no holder.
    pub fn holder_grams(&self) -> Decimal {
        self.own_spool
            .or(self.reusable_grams)
            .unwrap_or(Decimal::ZERO)
    }

    /// The holder as the history records it.
    pub fn holder(&self) -> Value {
        match (self.own_spool, &self.reusable_name, self.reusable_grams) {
            (Some(grams), _, _) => serde_json::json!({ "name": null, "grams": grams }),
            (None, Some(name), Some(grams)) => serde_json::json!({ "name": name, "grams": grams }),
            _ => Value::Null,
        }
    }

    /// Refuses a change that only a spool still in use can have.
    pub fn in_use(&self) -> Result<(), Failure> {
        if self.on_order {
            return Err(on_order());
        }
        if self.archived {
            return Err(Failure::Conflict(
                "This spool is used up or archived. Put it back first.".to_string(),
            ));
        }
        Ok(())
    }
}

/// The refusal for a change that waits until the spool is received.
pub fn on_order() -> Failure {
    Failure::Conflict("This spool is on order. Receive it first.".to_string())
}

pub fn no_spool() -> Failure {
    Failure::NotFound("No spool has that code.".to_string())
}

/// The spool with `code`, locked until `change` ends.
pub async fn current(change: &mut Change<'_>, code: &str) -> Result<Current, Failure> {
    let found: Option<Current> = sqlx::query_as(
        "select s.id, s.remaining_weight_grams as remaining, s.bought_as, \
         s.own_spool_weight_grams as own_spool, r.id as reusable_id, r.name as reusable_name, \
         r.empty_weight_grams as reusable_grams, s.archived_at is not null as archived, \
         s.removed_at is not null as removed, s.starting_weight_grams as starting, s.on_order \
         from spools s left join reusable_spool_types r on r.id = s.reusable_spool_type_id \
         where s.code = $1 for update of s",
    )
    .bind(code)
    .fetch_optional(&mut **change)
    .await?;
    found.ok_or_else(no_spool)
}

/// Lets the spool's NFC and Bambu RFID tags go to another spool. Its QR label still opens it.
pub async fn release_tags(change: &mut Change<'_>, spool: Uuid) -> Result<u64, sqlx::Error> {
    let released = sqlx::query(
        "update spool_tags set released_at = now() where spool_id = $1 and released_at is null",
    )
    .bind(spool)
    .execute(&mut **change)
    .await?;
    Ok(released.rows_affected())
}
