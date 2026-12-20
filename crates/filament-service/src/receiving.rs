//! Spools on order (#361, ADR 0026): the list of spools bought but not yet arrived, and Receive,
//! which puts one or several of them in a place and so into stock. Until then a spool has no
//! place, is matched to no AMS, and takes no usage, drying, move or weighing.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::IntoResponse;
use axum::response::Response;
use chrono::NaiveDate;
use filament::place::Destination;
use filament::spool_code::SpoolCode;
use serde::Deserialize;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::entry;
use crate::details::stored;
use crate::history;
use crate::history::Change;
use crate::moving;
use crate::my_spools::ColorName;
use crate::my_spools::FilamentName;

/// The most spools one Receive takes, which is more than any order holds.
const MOST_RECEIVED: usize = 100;

#[derive(Debug, sqlx::FromRow)]
struct Row {
    id: Uuid,
    code: String,
    details: sqlx::types::Json<Stored>,
    starting_grams: f64,
    price: Option<f64>,
    currency: Option<String>,
    bought_on: Option<NaiveDate>,
    seller: Option<String>,
    order_number: Option<String>,
}

#[derive(Debug, Serialize)]
struct OnOrder {
    id: Uuid,
    code: String,
    color: Option<ColorName>,
    filament: Option<FilamentName>,
    /// What the seller called a spool whose filament is still to be chosen.
    to_choose: Option<String>,
    starting_grams: f64,
    price: Option<f64>,
    currency: Option<String>,
    bought_on: Option<NaiveDate>,
    seller: Option<String>,
    order_number: Option<String>,
}

impl From<Row> for OnOrder {
    fn from(row: Row) -> Self {
        let found = entry(&row.details);
        OnOrder {
            id: row.id,
            code: row.code,
            color: found.as_ref().map(|entry| ColorName::from(&entry.color)),
            filament: found
                .as_ref()
                .map(|entry| FilamentName::from(&entry.filament)),
            to_choose: row.details.0.to_choose(),
            starting_grams: row.starting_grams,
            price: row.price,
            currency: row.currency,
            bought_on: row.bought_on,
            seller: row.seller,
            order_number: row.order_number,
        }
    }
}

/// The spools on order, the oldest order first and its spools in the order they were added.
pub async fn list(
    State(state): State<AppState>,
    axum::Extension(access): axum::Extension<crate::access::Inventory>,
) -> Result<Response, Failure> {
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "select s.id, s.code, ",
        stored!(),
        " as details, starting_weight_grams::float8 as starting_grams, case when $1 then price::float8 end as price, \
         case when $1 then currency end as currency, case when $1 then bought_on end as bought_on, \
         case when $1 then seller end as seller, case when $1 then order_number end as order_number \
         from spools s where on_order order by s.bought_on nulls last, number",
    ))
    .bind(access.can_edit)
    .fetch_all(&state.pool)
    .await?;
    let spools: Vec<OnOrder> = rows.into_iter().map(OnOrder::from).collect();
    Ok(Json(json!({ "spools": spools })).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receiving {
    /// The codes of the spools that arrived.
    spools: Vec<SpoolCode>,
    /// Where they go. Only one spool can take an AMS position.
    to: Destination,
}

impl Receiving {
    /// What is wrong with the request, the first rule it breaks; `None` when it breaks none.
    fn refusal(&self) -> Option<String> {
        let several = self.spools.len() > 1;
        [
            (
                self.spools.is_empty(),
                "Choose the spools that arrived.".to_string(),
            ),
            (
                self.spools.len() > MOST_RECEIVED,
                format!("Receive at most {MOST_RECEIVED} spools at once."),
            ),
            (
                self.to.place.is_none(),
                "Choose a place to put them in.".to_string(),
            ),
            (
                several && self.to.position.is_some(),
                "Only one spool can take an AMS position.".to_string(),
            ),
        ]
        .into_iter()
        .find_map(|(broken, text)| broken.then_some(text))
    }

    /// The codes to receive, sorted so two Receives lock them in the same order.
    fn codes(&self) -> Result<Vec<String>, Failure> {
        if let Some(text) = self.refusal() {
            return Err(Failure::Refused(text));
        }
        let mut codes: Vec<String> = self.spools.iter().map(|code| code.to_string()).collect();
        codes.sort();
        codes.dedup();
        Ok(codes)
    }
}

/// Receives the spools a person says arrived: each leaves the On order list for the place chosen.
pub async fn receive(
    State(state): State<AppState>,
    form: Result<Json<Receiving>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let codes = form.codes()?;
    let mut change = state.pool.begin().await?;
    moving::check_room(&mut change, &form.to, codes.len()).await?;
    for code in &codes {
        receive_one(&mut change, code, &form.to).await?;
    }
    change.commit().await?;
    Ok(Json(json!({ "received": codes })).into_response())
}

/// Takes the spool `code` off order and moves it to `to`, recording both.
async fn receive_one(change: &mut Change<'_>, code: &str, to: &Destination) -> Result<(), Failure> {
    let spool = history::current(change, code).await?;
    if !spool.on_order {
        return Err(Failure::Conflict(format!(
            "Spool {code} is not on order. It was received already."
        )));
    }
    sqlx::query("update spools set on_order = false where id = $1")
        .bind(spool.id)
        .execute(&mut **change)
        .await?;
    history::record(change, spool.id, "received", json!({})).await?;
    moving::place_it(change, spool.id, to).await
}
