//! Adding spools (#10), and the routes that read them (#123 step 5.2). The filament service is
//! the only writer of the spool tables.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::delete;
use axum::routing::get;
use axum::routing::patch;
use axum::routing::post;
use axum::routing::put;
use filament::details::Details;
use filament::details::Edits;
use filament::place::Destination;
use filament::place::check_position;
use filament::spool::BoughtAs;
use filament::spool::Checked;
use filament::spool::NewSpools;
use filament::spool::Of;
use filament::spool::Price;
use filament::spool::ToChoose;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::json;
use sqlx::Postgres;
use sqlx::Transaction;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::custom;
use crate::deleting;
use crate::details;
use crate::details_edit;
use crate::drying;
use crate::edit;
use crate::finishing;
use crate::history;
use crate::holders;
use crate::link_suggest;
use crate::linking;
use crate::moving;
use crate::my_spools;
use crate::one_spool;
use crate::place_edit;
use crate::places;
use crate::printer_places;
use crate::receiving;
use crate::removal;
use crate::rfid_tags;
use crate::tag_links::link_tag;
use crate::tags;
use crate::used_up;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/spools", get(my_spools::list).post(add))
        .route("/api/filament/spools/used-up", get(used_up::list))
        .route("/api/filament/spools/on-order", get(receiving::list))
        .route("/api/filament/spools/receive", post(receiving::receive))
        .route("/api/filament/spools/links", get(link_suggest::list))
        .route("/api/filament/spools/link", post(linking::link))
        .route(
            "/api/filament/spools/{code}",
            get(one_spool::one)
                .patch(edit::edit)
                .delete(deleting::delete),
        )
        .route(
            "/api/filament/spools/{code}/deleting",
            get(deleting::moving),
        )
        .route(
            "/api/filament/spools/{code}/removed",
            post(removal::removed).delete(removal::removed),
        )
        .route(
            "/api/filament/spools/{code}/details",
            get(details_edit::values).patch(details_edit::edit),
        )
        .route("/api/filament/spools/{code}/link", get(link_suggest::one))
        .route(
            "/api/filament/spools/{code}/choices",
            get(crate::to_choose::choices),
        )
        .route("/api/filament/spools/{code}/weight", post(finishing::weigh))
        .route(
            "/api/filament/spools/{code}/used-up",
            post(finishing::used_up),
        )
        .route(
            "/api/filament/spools/{code}/archive",
            post(finishing::archive),
        )
        .route(
            "/api/filament/spools/{code}/restore",
            post(finishing::restore),
        )
        .route("/api/filament/spools/{code}/holder", put(holders::put_on))
        .route("/api/filament/spools/{code}/place", put(moving::put))
        .route("/api/filament/spools/{code}/tags", post(tags::add))
        .route(
            "/api/filament/spools/{code}/tags/{id}",
            delete(tags::remove),
        )
        .route("/api/filament/spools/{code}/return", post(moving::put_back))
        .route(
            "/api/filament/places",
            get(places::overview).post(place_edit::add),
        )
        .route("/api/filament/places/order", put(place_edit::order))
        .route(
            "/api/filament/places/{id}",
            get(places::one)
                .patch(place_edit::edit)
                .delete(place_edit::delete),
        )
        .route("/api/filament/drying", post(drying::record))
        .route("/api/filament/drying/{id}", patch(drying::edit))
        .route(
            "/api/filament/reusable-spools",
            get(holders::list).post(holders::add),
        )
}

#[derive(Debug, Serialize)]
pub struct Added {
    pub id: Uuid,
    pub code: String,
}

/// Adds one or more identical spools, each with its own copy of its values: what the catalog has
/// for its color in the size bought, or a custom spool's values, linked to no color. Each gets
/// its own code.
async fn add(
    State(state): State<AppState>,
    form: Result<Json<NewSpools>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    let added = add_spools(&state, form, None).await?;
    Ok((StatusCode::CREATED, Json(json!({ "spools": added }))).into_response())
}

/// Adds the spools `form` asks for, for the app and the public API alike, and moves a single one
/// to `spot` in the same change, as a public API client places it.
pub async fn add_spools(
    state: &AppState,
    form: NewSpools,
    spot: Option<&Destination>,
) -> Result<Vec<Added>, Failure> {
    let mut ready = prepared(state, form).await?;
    if ready.spools.rfid_tag.is_some() {
        printer_places::sync(&state.pool).await?;
    }
    let mut transaction = state.pool.begin().await?;
    if let Some(tag) = &ready.spools.rfid_tag {
        let slot = rfid_tags::reported(&mut transaction, tag).await?;
        let requested = ready.spools.place.as_deref().map(places::normal);
        if (requested.is_some() && requested != slot.place)
            || (ready.spools.position.is_some() && ready.spools.position != slot.position)
        {
            return Err(Failure::Conflict(
                "The RFID tag is in a different slot. Choose its current slot.".to_string(),
            ));
        }
        ready.spools.place = slot.place;
        ready.spools.position = slot.position;
    }
    let added = insert_all(&mut transaction, &ready).await?;
    let spools = &ready.spools;
    if let [spool] = added.as_slice() {
        if let Some(tag) = &spools.nfc_tag {
            link_tag(&mut transaction, spool.id, "nfc", tag).await?;
        }
        if let Some(tag) = &spools.rfid_tag {
            link_tag(&mut transaction, spool.id, tag.kind.as_str(), &tag.value).await?;
        }
        if let Some(to) = spot {
            moving::move_to(&mut transaction, &spool.code, to).await?;
        }
    }
    transaction.commit().await?;
    Ok(added)
}

/// Spools that met the rules, with the values each will keep, ready to insert.
pub(crate) struct Prepared {
    spools: Checked,
    link: Option<Uuid>,
    copy: Option<Details>,
    edits: Edits,
}

/// Checks `form` and finds the values its spools keep: what the catalog has for its color in the
/// size bought, or a custom spool's values, linked to no color.
pub(crate) async fn prepared(state: &AppState, form: NewSpools) -> Result<Prepared, Failure> {
    let spools = form
        .check()
        .map_err(|refusal| Failure::Refused(refusal.message()))?;
    let (link, copy, edits) = match &spools.of {
        Of::ToChoose(_) => (None, None, Edits::default()),
        Of::Color(color) => {
            let (copy, edits) = color_copy(state, &spools, *color).await?;
            (Some(*color), Some(copy), edits)
        }
        Of::Custom(values) => {
            let copy = custom::copy(state, values, spools.size).await?;
            (None, Some(copy), Edits::default())
        }
    };
    Ok(Prepared {
        spools,
        link,
        copy,
        edits,
    })
}

/// What the catalog has for `color` in the size bought, and the edited values of the spool they
/// are added like.
async fn color_copy(
    state: &AppState,
    spools: &Checked,
    color: Uuid,
) -> Result<(Details, Edits), Failure> {
    let starting = f64::try_from(spools.starting_weight_grams).unwrap_or_default();
    let refill = spools.bought_as == BoughtAs::Refill;
    let copy = details::copy(
        &state.catalog,
        &color.to_string(),
        spools.size,
        starting,
        refill,
    )?
    .ok_or_else(|| Failure::Refused("That color is not in the catalog.".to_string()))?;
    let edits = match &spools.like {
        Some(code) => details_edit::kept(state, code, &copy).await?,
        None => Edits::default(),
    };
    Ok((copy, edits))
}

/// Inserts the spools `ready` holds, each with its own code, in the caller's transaction.
pub(crate) async fn insert_all(
    transaction: &mut Transaction<'_, Postgres>,
    ready: &Prepared,
) -> Result<Vec<Added>, Failure> {
    let spools = &ready.spools;
    let place = check_place(transaction, spools).await?;
    let mut added = Vec::new();
    for _ in 0..spools.count {
        added.push(
            insert(
                transaction,
                spools,
                ready.link,
                ready.copy.as_ref(),
                &ready.edits,
            )
            .await?,
        );
    }
    if let (Some((id, kind)), [spool]) = (place, added.as_slice()) {
        crate::displace::displace(transaction, id, &kind, spools.position, spool.id).await?;
    }
    Ok(added)
}

/// Refuses a place no place has, or a position that place does not have.
async fn check_place(
    transaction: &mut Transaction<'_, Postgres>,
    spools: &Checked,
) -> Result<Option<(Uuid, String)>, Failure> {
    let Some(place) = &spools.place else {
        return match spools.position {
            Some(_) => Err(Failure::Refused(
                "Choose the AMS for its position.".to_string(),
            )),
            None => Ok(None),
        };
    };
    let found: Option<(Uuid, String, Option<i32>)> =
        sqlx::query_as("select id, kind, position_count from places where code = $1 for share")
            .bind(crate::places::normal(place))
            .fetch_optional(&mut **transaction)
            .await?;
    let (id, kind, positions) =
        found.ok_or_else(|| Failure::Refused("No place has that code.".to_string()))?;
    check_position(positions, spools.position).map_err(Failure::Refused)?;
    if spools.count > 1 && (kind == "external" || spools.position.is_some()) {
        return Err(Failure::Refused(
            "A printer position takes one spool. Choose another place for several.".to_string(),
        ));
    }
    Ok(Some((id, kind)))
}

/// Inserts one spool, linked to catalog color `link` or to none, with its own values `edits`. Only
/// a spool whose filament is to be chosen has no copy; any other spool linked to no color has
/// values to show.
async fn insert(
    transaction: &mut Transaction<'_, Postgres>,
    spools: &Checked,
    link: Option<Uuid>,
    copy: Option<&Details>,
    edits: &Edits,
) -> Result<Added, Failure> {
    let id = Uuid::new_v4();
    let (price, currency) = match &spools.price {
        Some(price) => (Some(price.amount), Some(price.currency.as_str())),
        None => (None, None),
    };
    let code: String = sqlx::query_scalar(
        "insert into spools (id, catalog_id, place_id, home_place_id, starting_weight_grams, \
         remaining_weight_grams, bought_as, own_spool_weight_grams, price, currency, seller, \
         bought_on, lot, position, details, details_edited, order_number, notes, to_choose, \
         on_order) values ($1, $2, (select id from places where code = $3), \
         (select id from places where code = $3 and kind = any($16)), \
         $4, $12, $5, $6, $7, $8, $9, $10, $11, $13, $14, $15, $17, $18, $19, $20) returning code",
    )
    .bind(id)
    .bind(link)
    .bind(spools.place.as_deref().map(crate::places::normal))
    .bind(spools.starting_weight_grams)
    .bind(spools.bought_as.as_str())
    .bind(spools.own_spool_weight_grams)
    .bind(price)
    .bind(currency)
    .bind(spools.seller.as_deref())
    .bind(spools.bought_on)
    .bind(spools.lot.as_deref())
    .bind(spools.remaining_weight_grams)
    .bind(spools.position)
    .bind(copy.map(sqlx::types::Json))
    .bind(sqlx::types::Json(edits))
    .bind(&HOME_KINDS[..])
    .bind(spools.order_number.as_deref())
    .bind(spools.notes.as_deref())
    .bind(to_choose(spools).map(sqlx::types::Json))
    .bind(spools.on_order)
    .fetch_one(&mut **transaction)
    .await
    .map_err(too_large)?;
    let detail = added(
        spools.starting_weight_grams,
        spools.remaining_weight_grams,
        spools.bought_as,
        spools.price.as_ref(),
        spools.seller.as_deref(),
    );
    history::record(transaction, id, "added", detail).await?;
    Ok(Added { id, code })
}

/// The filament still to be chosen, for spools added as one.
fn to_choose(spools: &Checked) -> Option<&ToChoose> {
    match &spools.of {
        Of::ToChoose(to_choose) => Some(to_choose),
        _ => None,
    }
}

/// What the history records when a spool is added.
pub(crate) fn added(
    grams: Decimal,
    remaining: Decimal,
    bought_as: BoughtAs,
    price: Option<&Price>,
    seller: Option<&str>,
) -> serde_json::Value {
    json!({
        "grams": grams,
        "remaining_grams": remaining,
        "bought_as": bought_as.as_str(),
        "price": price.map(|price| price.amount),
        "currency": price.map(|price| price.currency.as_str()),
        "seller": seller,
    })
}

/// A number the columns cannot hold is the person's to fix, not a fault.
pub(crate) fn too_large(error: sqlx::Error) -> Failure {
    match &error {
        sqlx::Error::Database(database) if database.code().as_deref() == Some("22003") => {
            Failure::Refused("A weight or price is too large.".to_string())
        }
        _ => Failure::from(error),
    }
}

/// The kinds of place a spool added to one makes its home, the place it lives and goes back to.
pub(crate) const HOME_KINDS: [&str; 2] = ["shelf", "cabinet"];
