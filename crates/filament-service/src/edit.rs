//! Editing a spool's details (#123 step 5.3): its starting weight, its own spool's empty weight,
//! and what was paid, where and when. How it was bought never changes. The fields that changed go
//! into the spool's history, before and after.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use chrono::NaiveDate;
use filament::spool_change::CheckedEdit;
use filament::spool_change::SpoolEdit;
use filament::spool_code::SpoolCode;
use rust_decimal::Decimal;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::finishing::answer;
use crate::history::Change;
use crate::history::no_spool;
use crate::history::record;

/// The fields an edit can change, as they are stored.
#[derive(Debug, sqlx::FromRow)]
struct Details {
    id: Uuid,
    starting: Decimal,
    own_spool: Option<Decimal>,
    /// A refill, or a spool on a reusable spool type, has no empty weight of its own.
    on_own_spool: bool,
    bought_on: Option<NaiveDate>,
    seller: Option<String>,
    order_number: Option<String>,
    price: Option<Decimal>,
    currency: Option<String>,
    lot: Option<String>,
    notes: Option<String>,
}

async fn details(change: &mut Change<'_>, code: &str) -> Result<Details, Failure> {
    let found: Option<Details> = sqlx::query_as(
        "select id, starting_weight_grams as starting, own_spool_weight_grams as own_spool, \
         bought_as <> 'refill' and reusable_spool_type_id is null as on_own_spool, \
         bought_on, seller, order_number, price, currency, lot, notes from spools where code = $1 for update",
    )
    .bind(code)
    .fetch_optional(&mut **change)
    .await?;
    found.ok_or_else(no_spool)
}

/// The edited fields, each with what it was and what it is now.
fn changes(
    before: &Details,
    after: &CheckedEdit,
    own_spool: Option<Decimal>,
) -> Map<String, Value> {
    let price = |amount: Option<Decimal>, currency: Option<&str>| match (amount, currency) {
        (Some(amount), Some(currency)) => json!({ "amount": amount, "currency": currency }),
        _ => Value::Null,
    };
    let pairs = [
        (
            "starting_grams",
            json!(before.starting),
            json!(after.starting_weight_grams),
        ),
        (
            "empty_spool_grams",
            json!(before.own_spool),
            json!(own_spool),
        ),
        ("bought_on", json!(before.bought_on), json!(after.bought_on)),
        ("seller", json!(before.seller), json!(after.seller)),
        (
            "order_number",
            json!(before.order_number),
            json!(after.order_number),
        ),
        (
            "price",
            price(before.price, before.currency.as_deref()),
            price(
                after.price.as_ref().map(|price| price.amount),
                after.price.as_ref().map(|price| price.currency.as_str()),
            ),
        ),
        ("lot", json!(before.lot), json!(after.lot)),
        ("notes", json!(before.notes), json!(after.notes)),
    ];
    pairs
        .into_iter()
        .filter(|(_, from, to)| from != to)
        .map(|(field, from, to)| (field.to_string(), json!({ "from": from, "to": to })))
        .collect()
}

pub async fn edit(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    form: Result<Json<SpoolEdit>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let mut change = state.pool.begin().await?;
    apply(&mut change, &code, form).await?;
    change.commit().await?;
    answer(&state, &code).await
}

/// The spool `code`'s form as it is stored, for a public API client's patch to change.
pub async fn stored(change: &mut Change<'_>, code: &str) -> Result<SpoolEdit, Failure> {
    let now = details(change, code).await?;
    Ok(SpoolEdit {
        starting_weight_grams: now.starting,
        empty_spool_weight_grams: now.own_spool,
        bought_on: now.bought_on,
        seller: now.seller,
        order_number: now.order_number,
        price: now.price,
        currency: now.currency,
        lot: now.lot,
        notes: now.notes,
    })
}

/// Changes the spool `code` to `form` in `change`, for the app and the public API alike.
pub async fn apply(change: &mut Change<'_>, code: &str, form: SpoolEdit) -> Result<(), Failure> {
    let edit = form
        .check()
        .map_err(|refusal| Failure::Refused(refusal.message()))?;
    let before = details(change, code).await?;
    // Only a spool still on the spool it came on has an empty weight of its own to set or
    // correct; leaving it out keeps the one stored.
    let own_spool = match (before.on_own_spool, edit.empty_spool_weight_grams) {
        (true, Some(weight)) => Some(weight),
        (_, None) => before.own_spool,
        (false, Some(_)) => {
            return Err(Failure::Refused(
                "This spool is not on its own spool, so it has no empty weight to change. \
                 Move it to another spool instead."
                    .to_string(),
            ));
        }
    };
    let changed = changes(&before, &edit, own_spool);
    if changed.is_empty() {
        return Ok(());
    }
    let (price, currency) = match &edit.price {
        Some(price) => (Some(price.amount), Some(price.currency.as_str())),
        None => (None, None),
    };
    sqlx::query(
        "update spools set starting_weight_grams = $2, own_spool_weight_grams = $3, \
         bought_on = $4, seller = $5, price = $6, currency = $7, lot = $8, notes = $9, \
         order_number = $10 where id = $1",
    )
    .bind(before.id)
    .bind(edit.starting_weight_grams)
    .bind(own_spool)
    .bind(edit.bought_on)
    .bind(edit.seller.as_deref())
    .bind(price)
    .bind(currency)
    .bind(edit.lot.as_deref())
    .bind(edit.notes.as_deref())
    .bind(edit.order_number.as_deref())
    .execute(&mut **change)
    .await?;
    record(change, before.id, "edited", Value::Object(changed)).await?;
    Ok(())
}
