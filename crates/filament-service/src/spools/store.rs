use sea_query::{
    Expr, ExprTrait, LockType, PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgFunc,
};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use serde_json::Value;
use sqlx::AssertSqlSafe;

use super::{Checked, Details, Edits, HOME_KINDS, Postgres, Transaction, Uuid, to_choose};

pub(super) async fn shared_place(
    transaction: &mut Transaction<'_, Postgres>,
    code: String,
) -> sqlx::Result<Option<(Uuid, String, Option<i32>)>> {
    let (sql, args) = Query::select()
        .columns(["id", "kind", "position_count"])
        .from("places")
        .and_where(Expr::col("code").eq(code))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **transaction)
        .await
}

fn place_id(lookup: Expr) -> SelectStatement {
    Query::select()
        .column("id")
        .from("places")
        .and_where(lookup)
        .take()
}

pub(crate) fn home_place_id(lookup: Expr) -> Expr {
    let kinds = Vec::from(HOME_KINDS.map(str::to_owned));
    place_id(lookup)
        .and_where(Expr::col("kind").eq(PgFunc::any(kinds)))
        .take()
        .into()
}

pub(crate) fn json_value(value: &impl Serialize) -> sqlx::Result<Value> {
    serde_json::to_value(value).map_err(|error| sqlx::Error::Encode(error.into()))
}

pub(super) async fn insert(
    transaction: &mut Transaction<'_, Postgres>,
    id: Uuid,
    spools: &Checked,
    link: Option<Uuid>,
    copy: Option<&Details>,
    edits: &Edits,
) -> sqlx::Result<String> {
    let price = spools.price.as_ref();
    let place = Expr::col("code").eq(spools.place.as_deref().map(crate::places::normal));
    let (sql, args) = Query::insert()
        .into_table("spools")
        .columns([
            "id",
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
        .returning_col("code")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **transaction)
        .await
}
