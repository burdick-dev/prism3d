use sea_query::{Asterisk, Expr, Func, Query, SelectStatement};
use uuid::Uuid;

use crate::database::Engine;

pub(super) fn ordered_slots(
    engine: Engine,
    ids: &[Uuid],
    positions: &[i64],
) -> sqlx::Result<SelectStatement> {
    let mut slots = Query::select();
    match engine {
        Engine::Postgres => {
            slots.column(Asterisk).from_function(
                Func::cust("unnest")
                    .arg(ids.to_vec())
                    .arg(positions.to_vec()),
                "slots",
            );
        }
        Engine::Sqlite => {
            // Keep an unbounded queue reorder within SQLite's bind limit. JSON
            // pairs carry the positions as integers and the UUIDs as hex, which
            // SQLite converts back to the owner schema's BLOB representation.
            let rows: Vec<_> = ids
                .iter()
                .zip(positions)
                .map(|(id, pos)| (id.simple().to_string(), pos))
                .collect();
            let rows =
                serde_json::to_value(rows).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
            slots
                .expr(Expr::cust("unhex(json_extract(slots.value, '$[0]'))"))
                .expr(Expr::cust("json_extract(slots.value, '$[1]')"))
                .from_function(Func::cust("json_each").arg(rows), "slots");
        }
    }
    Ok(slots)
}
