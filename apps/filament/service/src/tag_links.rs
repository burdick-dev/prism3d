//! Linking NFC and RFID tags to spools as they are added, one at a time or all of an import's at
//! once. A tag is on one spool at a time.

use crate::database::{Engine, Transaction, expressions, query_tx};
use filament::import::plan::tag_key;
use sea_query::{Asterisk, CommonTableExpression, Expr, ExprTrait, Func, Query};
use uuid::Uuid;

use crate::Failure;

/// Links the tag `tag` of `kind` (`nfc`, or an RFID kind such as `bambu_rfid`) to `spool`, or
/// refuses it while another spool has it. An NFC tag is the same tag however it is written, so
/// `04:a1:b2` is refused while `04A1B2` is on a spool.
pub async fn link_tag(
    transaction: &mut Transaction<'_>,
    spool: Uuid,
    kind: &str,
    tag: &str,
) -> Result<Uuid, Failure> {
    if nfc_taken(transaction, kind, tag).await? {
        return Err(taken(kind));
    }
    let id = Uuid::new_v4();
    let linked = query_tx!(
        &mut *transaction,
        Query::insert()
            .into_table("spool_tags")
            .columns(["id", "spool_id", "kind", "value"])
            .values([
                Expr::val(id),
                Expr::val(spool),
                Expr::val(kind),
                Expr::val(tag),
            ])
            .expect("each tag column has one value"),
        query_with,
        execute
    );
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
    transaction: &mut Transaction<'_>,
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
    transaction: &mut Transaction<'_>,
    links: &[(Uuid, String)],
) -> Result<(), Failure> {
    lock_nfc(transaction).await?;
    let keys: Vec<String> = links.iter().map(|(_, tag)| tag_key(tag)).collect();
    if nfc_linked(transaction, &keys).await? {
        return Err(taken("nfc"));
    }
    insert_nfc_batch(transaction, links)
        .await
        .map_err(|error| match error {
            sqlx::Error::Database(error) if error.is_unique_violation() => taken("nfc"),
            other => Failure::from(other),
        })
}

async fn insert_nfc_batch(
    transaction: &mut Transaction<'_>,
    links: &[(Uuid, String)],
) -> sqlx::Result<()> {
    if transaction.engine() == Engine::Sqlite {
        return insert_sqlite_nfc(transaction, links).await;
    }
    let (spools, tags): (Vec<Uuid>, Vec<String>) = links.iter().cloned().unzip();
    // Name the two unnested columns in the CTE, since a function's table alias cannot name
    // them in SeaQuery. Keep two bound arrays regardless of batch size.
    let pairs = Query::select()
        .column(("t", Asterisk))
        .from_function(
            Func::cust("unnest")
                .arg(Func::cast_as(spools, "uuid[]"))
                .arg(Func::cast_as(tags, "text[]")),
            "t",
        )
        .take();
    let links = CommonTableExpression::new()
        .table_name("links")
        .columns(["spool", "tag"])
        .query(pairs)
        .to_owned();
    let rows = Query::select()
        .expr(Func::cust("gen_random_uuid"))
        .column("spool")
        .expr("nfc")
        .column("tag")
        .from("links")
        .take();
    query_tx!(
        &mut *transaction,
        Query::insert()
            .into_table("spool_tags")
            .columns(["id", "spool_id", "kind", "value"])
            .select_from(rows)
            .expect("each NFC tag column has one value")
            .with_cte(links),
        query_with,
        execute
    )
    .map(|_| ())
}

/// Waits for any other change linking an NFC tag. One lock for every NFC tag, not one per tag,
/// so an import of thousands holds just one.
async fn lock_nfc(transaction: &mut Transaction<'_>) -> Result<(), sqlx::Error> {
    if transaction.engine() == Engine::Sqlite {
        return Ok(());
    }
    let key = Func::cust("hashtext").arg("filament: nfc tag");
    query_tx!(
        &mut *transaction,
        Query::select().expr(Func::cust("pg_advisory_xact_lock").arg(key)),
        query_with,
        execute
    )
    .map(|_| ())
}

/// Whether any of `keys` ([`tag_key`]) is an NFC tag linked to a spool.
async fn nfc_linked(
    transaction: &mut Transaction<'_>,
    keys: &[String],
) -> Result<bool, sqlx::Error> {
    let engine = transaction.engine();
    let normalized = expressions::tag_key(engine, Expr::col("value"));
    let linked = Query::select()
        .expr(Expr::Constant(1.into()))
        .from("spool_tags")
        .and_where(Expr::col("kind").eq("nfc"))
        .and_where(Expr::col("released_at").is_null())
        .and_where(expressions::in_array(engine, normalized, keys.to_vec()))
        .take();
    query_tx!(
        &mut *transaction,
        Query::select().expr(Expr::exists(linked)),
        query_scalar_with,
        fetch_one
    )
}

async fn insert_sqlite_nfc(
    transaction: &mut Transaction<'_>,
    links: &[(Uuid, String)],
) -> sqlx::Result<()> {
    // Keep every chunk inside the import's transaction and below SQLite's bind limit.
    for links in links.chunks(200) {
        let mut insert = Query::insert();
        insert
            .into_table("spool_tags")
            .columns(["id", "spool_id", "kind", "value"]);
        for (spool, tag) in links {
            insert.values_panic([
                Expr::val(Uuid::new_v4()),
                Expr::val(*spool),
                Expr::val("nfc"),
                Expr::val(tag.as_str()),
            ]);
        }
        query_tx!(transaction, insert, query_with, execute)?;
    }
    Ok(())
}
