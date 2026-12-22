//! Persist only the digest. A replaced connection counts as revoked even
//! when nobody explicitly revoked the token.
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{Create, Grant, Summary};

pub(super) async fn insert(
    db: &mut PgConnection,
    id: Uuid,
    input: &Create,
    video_revision: Option<Uuid>,
    hash: &[u8],
    video_key: Option<&[u8]>,
) -> sqlx::Result<bool> {
    let saved = sqlx::query(
        "insert into overlay_tokens
            (id, printer_id, connection_revision, token_hash, label, fields, video_key, expires_at, video_revision)
         select $1, id, connection_revision, $4, $5, $6, $7, now() + make_interval(hours => $8), $9
         from printers where id = $2 and address is not null
           and array[connection_revision, camera_revision, still_revision, webcam_revision] = $3
         for share",
    )
    .bind(id)
    .bind(input.printer_id)
    .bind(input.revision.as_slice())
    .bind(hash)
    .bind(input.label.trim())
    .bind(&input.fields)
    .bind(video_key)
    .bind(input.lifetime_hours)
    .bind(video_revision.filter(|_| input.video))
    .execute(db)
    .await?;
    Ok(saved.rows_affected() != 0)
}

pub(super) async fn list(pool: &PgPool) -> sqlx::Result<Vec<Summary>> {
    sqlx::query_as(
        "select t.id, t.printer_id, t.label, t.fields, t.video_key is not null as video,
                extract(epoch from t.expires_at)::float8 as expires_at,
                t.revoked or t.connection_revision <> p.connection_revision
                    or (t.video_revision is not null and t.video_revision not in (p.camera_revision, p.still_revision)) as revoked
         from overlay_tokens t join printers p on p.id = t.printer_id
         where p.address is not null
         order by t.created_at desc, t.id desc",
    )
    .fetch_all(pool)
    .await
}

pub(super) async fn lookup(pool: &PgPool, hash: &[u8]) -> sqlx::Result<Option<Grant>> {
    sqlx::query_as(
        "select t.id, t.printer_id, t.fields, t.video_key,
                extract(epoch from t.expires_at)::float8 as expires_at
         from overlay_tokens t join printers p on p.id = t.printer_id
         where t.token_hash = $1 and not t.revoked and t.expires_at > now()
           and p.address is not null and p.connection_revision = t.connection_revision
           and (t.video_revision is null or t.video_revision in (p.camera_revision, p.still_revision))",
    )
    .bind(hash)
    .fetch_optional(pool)
    .await
}

pub(super) async fn revoke(db: &mut PgConnection, id: Uuid) -> sqlx::Result<bool> {
    let result = sqlx::query("update overlay_tokens set revoked = true where id = $1")
        .bind(id)
        .execute(db)
        .await?;
    Ok(result.rows_affected() != 0)
}
