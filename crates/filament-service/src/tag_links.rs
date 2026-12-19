//! Linking NFC and RFID tags to spools as they are added, one at a time or all of an import's at
//! once. A tag is on one spool at a time.

use filament::import::plan::tag_key;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

use crate::Failure;

/// Links the tag `tag` of `kind` (`nfc`, or an RFID kind such as `bambu_rfid`) to `spool`, or
/// refuses it while another spool has it. An NFC tag is the same tag however it is written, so
/// `04:a1:b2` is refused while `04A1B2` is on a spool.
pub async fn link_tag(
    transaction: &mut Transaction<'_, Postgres>,
    spool: Uuid,
    kind: &str,
    tag: &str,
) -> Result<Uuid, Failure> {
    if nfc_taken(transaction, kind, tag).await? {
        return Err(taken(kind));
    }
    let id = Uuid::new_v4();
    let linked =
        sqlx::query("insert into spool_tags (id, spool_id, kind, value) values ($1, $2, $3, $4)")
            .bind(id)
            .bind(spool)
            .bind(kind)
            .bind(tag)
            .execute(&mut **transaction)
            .await;
    match linked {
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Err(taken(kind)),
        other => other.map(|_| id).map_err(Failure::from),
    }
}

/// The refusal of a tag of `kind` another spool has.
fn taken(kind: &str) -> Failure {
    let named = if kind == "nfc" { "NFC" } else { "RFID" };
    Failure::Conflict(format!("That {named} tag is already on another spool."))
}

/// Whether an NFC tag `tag` is on a spool, compared by its letters and digits in upper case
/// ([`tag_key`]), as the import compares tags. It first waits for any other change linking an NFC
/// tag, so two at once cannot both find the same tag free.
async fn nfc_taken(
    transaction: &mut Transaction<'_, Postgres>,
    kind: &str,
    tag: &str,
) -> Result<bool, sqlx::Error> {
    if kind != "nfc" {
        return Ok(false);
    }
    lock_nfc(transaction).await?;
    nfc_linked(transaction, &[tag_key(tag)]).await
}

/// Links each NFC tag in `links` to its spool, all at once, or refuses them all when one is on
/// another spool. The import gives a tag in its file to one spool only.
pub async fn link_nfc_tags(
    transaction: &mut Transaction<'_, Postgres>,
    links: &[(Uuid, String)],
) -> Result<(), Failure> {
    lock_nfc(transaction).await?;
    let keys: Vec<String> = links.iter().map(|(_, tag)| tag_key(tag)).collect();
    if nfc_linked(transaction, &keys).await? {
        return Err(taken("nfc"));
    }
    let (spools, tags): (Vec<Uuid>, Vec<String>) = links.iter().cloned().unzip();
    sqlx::query(
        "insert into spool_tags (id, spool_id, kind, value) \
         select gen_random_uuid(), spool, 'nfc', tag from unnest($1::uuid[], $2::text[]) as t(spool, tag)",
    )
    .bind(spools)
    .bind(tags)
    .execute(&mut **transaction)
    .await
    .map(|_| ())
    .map_err(|error| match error {
        sqlx::Error::Database(error) if error.is_unique_violation() => taken("nfc"),
        other => Failure::from(other),
    })
}

/// Waits for any other change linking an NFC tag. One lock for every NFC tag, not one per tag,
/// so an import of thousands holds just one.
async fn lock_nfc(transaction: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: nfc tag'))")
        .execute(&mut **transaction)
        .await
        .map(|_| ())
}

/// Whether any of `keys` ([`tag_key`]) is an NFC tag linked to a spool.
async fn nfc_linked(
    transaction: &mut Transaction<'_, Postgres>,
    keys: &[String],
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select exists (select 1 from spool_tags where kind = 'nfc' and released_at is null \
         and upper(regexp_replace(value, '[^A-Za-z0-9]', '', 'g')) = any($1))",
    )
    .bind(keys)
    .fetch_one(&mut **transaction)
    .await
}
