//! Storing an import, in the caller's transaction: the shelves and reusable spool types it adds,
//! then each spool, with a code as Add a spool gives one, with its history, its NFC tags and the
//! `spool_imports` row that makes a later import of the same app's file skip it. A used-up spool
//! is added used up, archived as Mark as used up leaves one.

use crate::database::query_tx;
use filament::import::Source;
use filament::import::commit::Commit;
use filament::import::commit::Holder;
use filament::import::commit::NewSpool;
use filament::import::commit::Target;
use rust_decimal::Decimal;
use sea_query::{Expr, ExprTrait, Func, Query};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::Failure;
use crate::history::Change;
use crate::history::record;
use crate::import_yours::source_name;
use crate::spools::added;
use crate::spools::store::{home_place_id, json_value};
use crate::spools::too_large;
use crate::tag_links::link_nfc_tags;

/// What an import added.
#[derive(Debug, Serialize)]
pub struct Added {
    pub spools: usize,
    /// The new spools' codes, in file order.
    pub codes: Vec<String>,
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
    let mut codes = Vec::new();
    let mut tags = Vec::new();
    for spool in &commit.spools {
        codes.push(add_spool(change, source, spool, &made, &mut tags).await?);
    }
    link_nfc_tags(change, &tags).await?;
    Ok(Added {
        spools: codes.len(),
        codes,
        places_created: made.places.len(),
        reusable_spools_created: made.reusable.len(),
        skipped: commit.skipped,
    })
}

/// A shelf of one column and one row, last in your order, as Places adds one.
async fn add_place(change: &mut Change<'_>, name: &str) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    let last = Func::coalesce([
        Expr::from(Func::max(Expr::col("position"))),
        Expr::Constant(0.into()),
    ]);
    let position = Query::select()
        .expr(Expr::from(last).add(Expr::Constant(1.into())))
        .from("places")
        .take();
    query_tx!(
        &mut *change,
        Query::insert()
            .into_table("places")
            .columns([
                "id",
                "code",
                "kind",
                "name",
                "column_count",
                "row_count",
                "position",
            ])
            .values([
                Expr::val(id),
                crate::database::place_code(change.engine()),
                Expr::val("shelf"),
                Expr::val(name),
                Expr::val(1),
                Expr::val(1),
                position.into(),
            ])
            .expect("each imported place column has one value"),
        query_with,
        execute
    )?;
    Ok(id)
}

async fn add_reusable(
    change: &mut Change<'_>,
    name: &str,
    grams: Decimal,
) -> Result<Uuid, Failure> {
    let id = Uuid::new_v4();
    query_tx!(
        &mut *change,
        Query::insert()
            .into_table("reusable_spool_types")
            .columns(["id", "name", "empty_weight_grams"])
            .values([Expr::val(id), Expr::val(name), Expr::val(grams)])
            .expect("each imported holder column has one value"),
        query_with,
        execute
    )
    .map_err(too_large)?;
    Ok(id)
}

/// Adds one spool and answers its code. Its NFC tags join `tags`, linked once every spool is in.
async fn add_spool(
    change: &mut Change<'_>,
    source: Source,
    spool: &NewSpool,
    made: &Made,
    tags: &mut Vec<(Uuid, String)>,
) -> Result<String, Failure> {
    let id = Uuid::new_v4();
    let code = insert(change, id, spool, made).await?;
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
    tags.extend(spool.tags.iter().map(|tag| (id, tag.clone())));
    imported(change, source, &spool.source_id, id).await?;
    Ok(code)
}

async fn insert(
    change: &mut Change<'_>,
    id: Uuid,
    spool: &NewSpool,
    made: &Made,
) -> Result<String, Failure> {
    let place = spool.place.map(|target| made.place(target));
    let holder = spool.holder.map(|holder| made.holder(holder));
    let price = spool.price.as_ref();
    query_tx!(
        &mut *change,
        Query::insert()
            .into_table("spools")
            .columns([
                "id",
                "code",
                "catalog_id",
                "place_id",
                "home_place_id",
                "starting_weight_grams",
                "remaining_weight_grams",
                "bought_as",
                "own_spool_weight_grams",
                "reusable_spool_type_id",
                "price",
                "currency",
                "seller",
                "bought_on",
                "lot",
                "notes",
                "details",
                "details_edited",
                "archived_at",
            ])
            .values([
                Expr::val(id),
                crate::database::spool_code(change.engine()),
                Expr::val(spool.catalog_id),
                Expr::val(place),
                home_place_id(Expr::col("id").eq(place)),
                Expr::val(spool.starting_grams),
                Expr::val(spool.remaining_grams),
                Expr::val(spool.bought_as.as_str()),
                Expr::val(spool.own_spool_grams),
                Expr::val(holder),
                Expr::val(price.map(|price| price.amount)),
                Expr::val(price.map(|price| price.currency.as_str())),
                Expr::val(spool.seller.as_deref()),
                Expr::val(spool.bought_on),
                Expr::val(spool.lot.as_deref()),
                Expr::val(spool.notes.as_deref()),
                Expr::val(json_value(&spool.details)?),
                Expr::val(json_value(&spool.edits)?),
                Expr::case(
                    Expr::val(spool.used_up),
                    crate::database::now(change.engine())
                )
                .into(),
            ])
            .expect("each imported spool column has one value")
            .returning_col("code"),
        query_scalar_with,
        fetch_one
    )
    .map_err(too_large)
}

/// Records the app and the spool's id there. The reader refuses a file that repeats an id, and
/// the preview skips an id recorded before, so each is recorded once.
async fn imported(
    change: &mut Change<'_>,
    source: Source,
    source_id: &str,
    spool: Uuid,
) -> Result<(), sqlx::Error> {
    query_tx!(
        &mut *change,
        Query::insert()
            .into_table("spool_imports")
            .columns(["source", "source_id", "spool_id"])
            .values([
                Expr::val(source_name(source)),
                Expr::val(source_id),
                Expr::val(spool),
            ])
            .expect("each spool import column has one value"),
        query_with,
        execute
    )?;
    Ok(())
}
