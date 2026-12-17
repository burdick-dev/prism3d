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
use filament::import::plan::tag_key;
use filament::place::Destination;
use filament::place::check_position;
use filament::spool::BoughtAs;
use filament::spool::Checked;
use filament::spool::NewSpools;
use filament::spool::Of;
use filament::spool::Price;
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
use crate::removal;
use crate::rfid_tags;
use crate::tags;
use crate::used_up;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/spools", get(my_spools::list).post(add))
        .route("/api/filament/spools/used-up", get(used_up::list))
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
    let spools = form
        .check()
        .map_err(|refusal| Failure::Refused(refusal.message()))?;
    let starting = f64::try_from(spools.starting_weight_grams).unwrap_or_default();
    let refill = spools.bought_as == BoughtAs::Refill;
    let (link, copy, edits) = match &spools.of {
        Of::Color(color) => {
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
            (Some(*color), copy, edits)
        }
        Of::Custom(values) => {
            let copy = custom::copy(state, values, spools.size).await?;
            (None, copy, Edits::default())
        }
    };
    let mut transaction = state.pool.begin().await?;
    check_place(&mut transaction, &spools).await?;
    let mut added = Vec::new();
    for _ in 0..spools.count {
        added.push(insert(&mut transaction, &spools, link, &copy, &edits).await?);
    }
    if let [spool] = added.as_slice() {
        if let Some(tag) = &spools.nfc_tag {
            link_tag(&mut transaction, spool.id, "nfc", tag).await?;
        }
        if let Some(tag) = &spools.rfid_tag {
            rfid_tags::reported(&mut transaction, tag).await?;
            link_tag(&mut transaction, spool.id, tag.kind.as_str(), &tag.value).await?;
        }
        if let Some(to) = spot {
            moving::move_to(&mut transaction, &spool.code, to).await?;
        }
    }
    transaction.commit().await?;
    Ok(added)
}

/// Refuses a place no place has, or a position that place does not have.
async fn check_place(
    transaction: &mut Transaction<'_, Postgres>,
    spools: &Checked,
) -> Result<(), Failure> {
    let Some(place) = &spools.place else {
        return match spools.position {
            Some(_) => Err(Failure::Refused(
                "Choose the AMS for its position.".to_string(),
            )),
            None => Ok(()),
        };
    };
    let positions: Option<Option<i32>> =
        sqlx::query_scalar("select position_count from places where code = $1")
            .bind(crate::places::normal(place))
            .fetch_optional(&mut **transaction)
            .await?;
    let positions =
        positions.ok_or_else(|| Failure::Refused("No place has that code.".to_string()))?;
    check_position(positions, spools.position).map_err(Failure::Refused)?;
    Ok(())
}

/// Inserts one spool, linked to catalog color `link` or to none, with its own values `edits`. Its
/// copy is never left out, so a spool linked to no color always has values to show.
async fn insert(
    transaction: &mut Transaction<'_, Postgres>,
    spools: &Checked,
    link: Option<Uuid>,
    copy: &Details,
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
         bought_on, lot, position, details, details_edited, order_number, notes) values ($1, $2, \
         (select id from places where code = $3), \
         (select id from places where code = $3 and kind = any($16)), \
         $4, $12, $5, $6, $7, $8, $9, $10, $11, $13, $14, $15, $17, $18) returning code",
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
    .bind(sqlx::types::Json(copy))
    .bind(sqlx::types::Json(edits))
    .bind(&HOME_KINDS[..])
    .bind(spools.order_number.as_deref())
    .bind(spools.notes.as_deref())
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
