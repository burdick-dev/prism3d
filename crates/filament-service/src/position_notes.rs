//! What a printer's report cannot settle about a position (#181), passed on to Places as the code
//! the printer service wrote: an H3C's PrintTool 1 reads the same whether its spool is in slot 1's
//! bypass or on the external holder, so its position says the spool may be on the external
//! holder. Read when Places is, never stored here.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::Failure;
use crate::printer_moves::report_place;

/// A note about one spot of an AMS or external holder.
#[derive(Debug, Serialize)]
pub struct Note {
    /// The AMS position, or `null` on an external holder.
    position: Option<i32>,
    /// A code the app words, such as `may_be_on_external_holder`.
    note: String,
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    place_id: Uuid,
    kind: String,
    position: i32,
    note: String,
}

/// Each AMS or external holder's attached spots that have a note, by place.
pub async fn by_place(pool: &PgPool) -> Result<HashMap<Uuid, Vec<Note>>, Failure> {
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "select p.id as place_id, p.kind, pp.position, pp.note \
         from printer_positions pp ",
        report_place!(),
        " where pp.attached and pp.note is not null order by p.id, pp.position",
    ))
    .fetch_all(pool)
    .await?;
    let mut found: HashMap<Uuid, Vec<Note>> = HashMap::new();
    for row in rows {
        found.entry(row.place_id).or_default().push(Note {
            position: (row.kind == "ams").then_some(row.position),
            note: row.note,
        });
    }
    Ok(found)
}
