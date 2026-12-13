//! Storing an import, in the caller's transaction: the shelves and reusable spool types it adds,
//! then each spool, numbered as Add a spool numbers them, with its history, its NFC tags and the
//! `spool_imports` row that makes a later import of the same app's file skip it. A used-up spool
//! is added used up, archived as Mark as used up leaves one.

use filament::import::Source;
use filament::import::commit::Commit;
use filament::import::commit::Holder;
use filament::import::commit::NewSpool;
use filament::import::commit::Target;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::Failure;
use crate::history::Change;
use crate::history::record;
use crate::import_yours::source_name;
use crate::spools::HOME_KINDS;
use crate::spools::added;
use crate::spools::too_large;

/// What an import added.
#[derive(Debug, Serialize)]
pub struct Added {
    pub spools: usize,
    /// The new spools' numbers, in file order.
    pub numbers: Vec<i64>,
    pub places_created: usize,
    pub reusable_spools_created: usize,
    pub skipped: usize,
}

/// The ids of what the import adds, by the order the commit lists them.
struct Made {
    places: Vec<Uuid>,
    reusable: Vec<Uuid>,
}

impl Made {
    fn place(&self, target: Target) -> Uuid {
        match target {
            Target::Yours(id) => id,
            Target::New(at) => self.places[at],
        }
    }

    fn holder(&self, holder: Holder) -> Uuid {
        match holder {
            Holder::Yours(id) => id,
            Holder::New(at) => self.reusable[at],
        }
    }
}

pub async fn store(
    change: &mut Change<'_>,
    source: Source,
    commit: &Commit,
) -> Result<Added, Failure> {
    let mut made = Made {
        places: Vec::new(),
        reusable: Vec::new(),
    };
    for name in &commit.places {
        made.places.push(add_place(change, name).await?);
    }
    for (name, grams) in &commit.reusable_spools {
        made.reusable
            .push(add_reusable(change, name, *grams).await?);
    }
    let mut numbers = Vec::new();
    for spool in &commit.spools {
        numbers.push(add_spool(change, source, spool, &made).await?);
    }
    Ok(Added {
        spools: numbers.len(),
        numbers,
        places_created: made.places.len(),
        reusable_spools_created: made.reusable.len(),
        skipped: commit.skipped,
    })
}

/// A shelf of one column and one row, last in your order, as Places adds one.
async fn add_place(change: &mut Change<'_>, name: &str) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into places (id, kind, name, column_count, row_count, position) \
         values ($1, 'shelf', $2, 1, 1, (select coalesce(max(position), 0) + 1 from places))",
    )
    .bind(id)
    .bind(name)
    .execute(&mut **change)
    .await?;
    Ok(id)
}

async fn add_reusable(
    change: &mut Change<'_>,
    name: &str,
    grams: Decimal,
) -> Result<Uuid, Failure> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into reusable_spool_types (id, name, empty_weight_grams) values ($1, $2, $3)",
    )
    .bind(id)
    .bind(name)
    .bind(grams)
    .execute(&mut **change)
    .await
    .map_err(too_large)?;
    Ok(id)
}

/// Adds one spool and answers its number.
async fn add_spool(
    change: &mut Change<'_>,
    source: Source,
    spool: &NewSpool,
    made: &Made,
) -> Result<i64, Failure> {
    let id = Uuid::new_v4();
    let number = insert(change, id, spool, made).await?;
    let mut detail = added(
        spool.starting_grams,
        spool.remaining_grams,
        spool.bought_as,
        spool.price.as_ref(),
        spool.seller.as_deref(),
    );
    detail["imported_from"] = json!(source_name(source));
    record(change, id, "added", detail).await?;
    if spool.used_up {
        let detail = json!({ "from": 0, "cause": "imported", "tags_released": 0 });
        record(change, id, "used_up", detail).await?;
    }
    for tag in &spool.tags {
        link_nfc(change, id, tag).await?;
    }
    imported(change, source, &spool.source_id, id).await?;
    Ok(number)
}

async fn insert(
    change: &mut Change<'_>,
    id: Uuid,
    spool: &NewSpool,
    made: &Made,
) -> Result<i64, Failure> {
    let place = spool.place.map(|target| made.place(target));
    let holder = spool.holder.map(|holder| made.holder(holder));
    let price = spool.price.as_ref();
    sqlx::query_scalar(
        "insert into spools (id, catalog_id, place_id, home_place_id, starting_weight_grams, \
         remaining_weight_grams, bought_as, own_spool_weight_grams, reusable_spool_type_id, \
         price, currency, seller, bought_on, lot, notes, details, details_edited, archived_at) \
         values ($1, $2, $3, (select id from places where id = $3 and kind = any($18)), $4, $5, \
         $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, case when $17 then now() end) \
         returning number",
    )
    .bind(id)
    .bind(spool.catalog_id)
    .bind(place)
    .bind(spool.starting_grams)
    .bind(spool.remaining_grams)
    .bind(spool.bought_as.as_str())
    .bind(spool.own_spool_grams)
    .bind(holder)
    .bind(price.map(|price| price.amount))
    .bind(price.map(|price| price.currency.as_str()))
    .bind(spool.seller.as_deref())
    .bind(spool.bought_on)
    .bind(spool.lot.as_deref())
    .bind(spool.notes.as_deref())
    .bind(sqlx::types::Json(&spool.details))
    .bind(sqlx::types::Json(&spool.edits))
    .bind(spool.used_up)
    .bind(&HOME_KINDS[..])
    .fetch_one(&mut **change)
    .await
    .map_err(too_large)
}

async fn link_nfc(change: &mut Change<'_>, spool: Uuid, tag: &str) -> Result<(), sqlx::Error> {
    sqlx::query("insert into spool_tags (id, spool_id, kind, value) values ($1, $2, 'nfc', $3)")
        .bind(Uuid::new_v4())
        .bind(spool)
        .bind(tag)
        .execute(&mut **change)
        .await?;
    Ok(())
}

/// Records the app and the spool's id there. A file that lists one id twice is refused.
async fn imported(
    change: &mut Change<'_>,
    source: Source,
    source_id: &str,
    spool: Uuid,
) -> Result<(), Failure> {
    let recorded =
        sqlx::query("insert into spool_imports (source, source_id, spool_id) values ($1, $2, $3)")
            .bind(source_name(source))
            .bind(source_id)
            .bind(spool)
            .execute(&mut **change)
            .await;
    match recorded {
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Err(Failure::Refused(
            format!("The file lists spool {source_id} more than once."),
        )),
        other => other.map(|_| ()).map_err(Failure::from),
    }
}
