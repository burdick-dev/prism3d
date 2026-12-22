//! Resolve the dryer and spool codes a person picked when recording a run.

use std::collections::HashMap;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::spool_name::spool_name;

/// The id of the dryer with `code`, refusing a place that is not a dryer. A run somewhere else
/// names no place.
pub(super) async fn dryer(change: &mut PgConnection, code: &str) -> Result<Uuid, Failure> {
    let found: Option<(Uuid, String)> =
        sqlx::query_as("select id, kind from places where code = $1")
            .bind(crate::places::normal(code))
            .fetch_optional(&mut *change)
            .await?;
    match found {
        None => Err(crate::places::no_place()),
        Some((id, kind)) if kind == "dryer" => Ok(id),
        Some(_) => Err(Failure::Refused(
            "Pick a dryer, or Somewhere else.".to_string(),
        )),
    }
}

/// Why the spool `code` can't be dried: a conflict while it is on order, as every change that
/// needs it in hand is, and a refusal once it is used up.
fn not_dried(code: &str, unready: &str, stored: &Stored) -> Failure {
    let text = format!(
        "Spool {} {unready}, so it can't be dried.",
        spool_name(code, stored)
    );
    if unready == "is on order" {
        return Failure::Conflict(text);
    }
    Failure::Refused(text)
}

/// The ids of the spools with `codes`, each one neither used up nor on order.
/// Hold them in id order until the transaction records their participation.
pub(crate) async fn in_use(
    change: &mut PgConnection,
    codes: &[&str],
) -> Result<Vec<Uuid>, Failure> {
    let found: Vec<(String, Uuid, Option<String>, sqlx::types::Json<Stored>)> =
        sqlx::query_as(concat!(
            "select s.code, s.id, case when s.on_order then 'is on order' \
             when s.archived_at is not null then 'is used up' end, ",
            stored!(),
            " from spools s where s.code = any($1) order by s.id for share of s"
        ))
        .bind(codes)
        .fetch_all(&mut *change)
        .await?;
    let by_code: HashMap<String, (Uuid, Option<String>, sqlx::types::Json<Stored>)> = found
        .into_iter()
        .map(|(code, id, unready, stored)| (code, (id, unready, stored)))
        .collect();
    codes
        .iter()
        .map(|code| match by_code.get(*code) {
            None => Err(Failure::NotFound(format!("No spool has the code {code}."))),
            Some((_, Some(unready), stored)) => Err(not_dried(code, unready, &stored.0)),
            Some((id, None, _)) => Ok(*id),
        })
        .collect()
}
