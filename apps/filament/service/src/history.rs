//! Writing a spool's history (#123 step 5.3), and the spool a change works on, held until the
//! change is stored so two changes to one spool cannot interleave.

use crate::database::Transaction;
use crate::database::query_tx;
use rust_decimal::Decimal;
use sea_query::{Expr, ExprTrait, JoinType, LockType, Query};
use serde_json::Value;
use uuid::Uuid;

use crate::Failure;

pub type Change<'a> = Transaction<'a>;

/// Adds one change to the spool's history.
pub async fn record(
    change: &mut Change<'_>,
    spool: Uuid,
    kind: &str,
    detail: Value,
) -> Result<(), sqlx::Error> {
    query_tx!(
        &mut *change,
        Query::insert()
            .into_table("spool_events")
            .columns(["id", "spool_id", "kind", "detail", "created_at"])
            .values([
                Expr::val(Uuid::new_v4()),
                Expr::val(spool),
                Expr::val(kind),
                Expr::val(detail),
                change.history_time(),
            ])
            .expect("each spool event column has one value"),
        query_with,
        execute
    )?;
    Ok(())
}

/// The spool a change works on, as it is before the change.
#[derive(Debug, sqlx::FromRow)]
pub struct Current {
    pub id: Uuid,
    #[sqlx(try_from = "crate::database::Stored<Decimal>")]
    pub remaining: Decimal,
    pub bought_as: String,
    #[sqlx(try_from = "crate::database::Stored<Option<Decimal>>")]
    pub own_spool: Option<Decimal>,
    pub reusable_id: Option<Uuid>,
    pub reusable_name: Option<String>,
    #[sqlx(try_from = "crate::database::Stored<Option<Decimal>>")]
    pub reusable_grams: Option<Decimal>,
    pub archived: bool,
    pub removed: bool,
    #[sqlx(try_from = "crate::database::Stored<Decimal>")]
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
    let found: Option<Current> = query_tx!(
        &mut *change,
        Query::select()
            .columns([("s", "id"), ("s", "bought_as"), ("s", "on_order")])
            .expr_as(Expr::col(("s", "remaining_weight_grams")), "remaining")
            .expr_as(Expr::col(("s", "own_spool_weight_grams")), "own_spool")
            .expr_as(Expr::col(("r", "id")), "reusable_id")
            .expr_as(Expr::col(("r", "name")), "reusable_name")
            .expr_as(Expr::col(("r", "empty_weight_grams")), "reusable_grams")
            .expr_as(Expr::col(("s", "archived_at")).is_not_null(), "archived")
            .expr_as(Expr::col(("s", "removed_at")).is_not_null(), "removed")
            .expr_as(Expr::col(("s", "starting_weight_grams")), "starting")
            .from_as("spools", "s")
            .join_as(
                JoinType::LeftJoin,
                "reusable_spool_types",
                "r",
                Expr::col(("r", "id")).equals(("s", "reusable_spool_type_id")),
            )
            .and_where(Expr::col(("s", "code")).eq(code))
            .lock_with_tables(LockType::Update, ["s"]),
        query_as_with,
        fetch_optional
    )?;
    found.ok_or_else(no_spool)
}

/// Lets the spool's NFC and Bambu RFID tags go to another spool. Its QR label still opens it.
pub async fn release_tags(change: &mut Change<'_>, spool: Uuid) -> Result<u64, sqlx::Error> {
    let released = query_tx!(
        &mut *change,
        Query::update()
            .table("spool_tags")
            .value("released_at", crate::database::now(change.engine()))
            .and_where(Expr::col("spool_id").eq(spool))
            .and_where(Expr::col("released_at").is_null()),
        query_with,
        execute
    )?;
    Ok(released.rows_affected())
}
