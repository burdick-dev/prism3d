use crate::database::{Transaction, query_tx};
use sea_query::{Expr, ExprTrait, LockType, Query, SelectStatement};
use serde::Serialize;
use serde_json::Value;

use super::{Checked, Details, Edits, HOME_KINDS, Uuid, to_choose};

pub(super) async fn shared_place(
    transaction: &mut Transaction<'_>,
    code: String,
) -> sqlx::Result<Option<(Uuid, String, Option<i32>)>> {
    query_tx!(
        &mut *transaction,
        Query::select()
            .columns(["id", "kind", "position_count"])
            .from("places")
            .and_where(Expr::col("code").eq(code))
            .lock(LockType::Share),
        query_as_with,
        fetch_optional
    )
}

fn place_id(lookup: Expr) -> SelectStatement {
    Query::select()
        .column("id")
        .from("places")
        .and_where(lookup)
        .take()
}

pub(crate) fn home_place_id(lookup: Expr) -> Expr {
    place_id(lookup)
        .and_where(Expr::col("kind").is_in(HOME_KINDS))
        .take()
        .into()
}

pub(crate) fn json_value(value: &impl Serialize) -> sqlx::Result<Value> {
    serde_json::to_value(value).map_err(|error| sqlx::Error::Encode(error.into()))
}

pub(super) async fn insert(
    transaction: &mut Transaction<'_>,
    id: Uuid,
    spools: &Checked,
    link: Option<Uuid>,
    copy: Option<&Details>,
    edits: &Edits,
) -> sqlx::Result<String> {
    let price = spools.price.as_ref();
    let place = Expr::col("code").eq(spools.place.as_deref().map(crate::places::normal));
    query_tx!(
        &mut *transaction,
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
                "price",
                "currency",
                "seller",
                "bought_on",
                "lot",
                "position",
                "details",
                "details_edited",
                "order_number",
                "notes",
                "to_choose",
                "on_order",
            ])
            .values([
                Expr::val(id),
                crate::database::spool_code(transaction.engine()),
                Expr::val(link),
                place_id(place.clone()).into(),
                home_place_id(place),
                Expr::val(spools.starting_weight_grams),
                Expr::val(spools.remaining_weight_grams),
                Expr::val(spools.bought_as.as_str()),
                Expr::val(spools.own_spool_weight_grams),
                Expr::val(price.map(|price| price.amount)),
                Expr::val(price.map(|price| price.currency.as_str())),
                Expr::val(spools.seller.as_deref()),
                Expr::val(spools.bought_on),
                Expr::val(spools.lot.as_deref()),
                Expr::val(spools.position),
                Expr::val(copy.map(json_value).transpose()?),
                Expr::val(json_value(edits)?),
                Expr::val(spools.order_number.as_deref()),
                Expr::val(spools.notes.as_deref()),
                Expr::val(to_choose(spools).map(json_value).transpose()?),
                Expr::val(spools.on_order),
            ])
            .expect("each spool column has one value")
            .returning_col("code"),
        query_scalar_with,
        fetch_one
    )
}
