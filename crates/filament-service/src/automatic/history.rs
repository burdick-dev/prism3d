//! Each stay in a dryer is one run on that spool's history, even if it left and came back.

use sqlx::PgConnection;
use uuid::Uuid;

use super::Span;

/// Rebuild the history in the same transaction that completes or corrects the session.
/// Deleting an entry also deletes its spool link. An empty session has no entries.
pub(super) async fn replace(
    db: &mut PgConnection,
    session: Uuid,
    place: Uuid,
    spans: &[Span],
) -> sqlx::Result<()> {
    sqlx::query("delete from drying_entries where automatic_session_id = $1")
        .bind(session)
        .execute(&mut *db)
        .await?;

    // Give each span its own id before inserting, so the links don't depend on row order.
    sqlx::query(
        "with stays as ( \
             select gen_random_uuid() as id, spool_id, started_at, ended_at \
             from unnest($3::uuid[], $4::timestamptz[], $5::timestamptz[]) \
                 as span(spool_id, started_at, ended_at) \
         ), added as ( \
             insert into drying_entries (id, automatic_session_id, place_id, started_at, automatic_end, duration_seconds) \
             select id, $1, $2, started_at, ended_at, \
                 greatest(1, round(extract(epoch from ended_at - started_at)))::bigint \
             from stays returning id \
         ) \
         insert into drying_entry_spools (drying_entry_id, spool_id) \
         select id, spool_id from added join stays using (id)",
    )
    .bind(session)
    .bind(place)
    .bind(spans.iter().map(|s| s.spool_id).collect::<Vec<_>>())
    .bind(spans.iter().map(|s| s.started_at).collect::<Vec<_>>())
    .bind(spans.iter().map(|s| s.ended_at).collect::<Vec<_>>())
    .execute(db)
    .await?;
    Ok(())
}
