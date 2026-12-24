//! Adding spools (#10), and the routes that read them (#123 step 5.2). The filament service is
//! the only writer of the spool tables.

use crate::database::Transaction;
use axum::Router;
use axum::routing::delete;
use axum::routing::get;
use axum::routing::patch;
use axum::routing::post;
use axum::routing::put;
use filament::details::Details;
use filament::details::Edits;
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
use crate::receiving;
use crate::removal;
use crate::tags;
use crate::used_up;

mod add;
pub(crate) mod store;
use add::add;
pub use add::add_spools;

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
    transaction: &mut Transaction<'_>,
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
    transaction: &mut Transaction<'_>,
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
    let found = store::shared_place(transaction, crate::places::normal(place)).await?;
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
    transaction: &mut Transaction<'_>,
    spools: &Checked,
    link: Option<Uuid>,
    copy: Option<&Details>,
    edits: &Edits,
) -> Result<Added, Failure> {
    let id = Uuid::new_v4();
    let code = store::insert(transaction, id, spools, link, copy, edits)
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
    if error.as_database_error().is_some_and(|db| {
        db.code().as_deref() == Some("22003")
            || (db.is_check_violation()
                && matches!(
                    db.message().strip_prefix("CHECK constraint failed: "),
                    Some(
                        "reusable_spool_types_empty_weight_grams_check"
                            | "spools_own_spool_weight_nonnegative"
                            | "spools_remaining_weight_nonnegative"
                            | "spools_starting_weight_nonnegative"
                            | "spools_price_nonnegative"
                    )
                ))
    }) {
        Failure::Refused("A weight or price is too large.".to_string())
    } else {
        error.into()
    }
}

/// The kinds of place a spool added to one makes its home, the place it lives and goes back to.
pub(crate) const HOME_KINDS: [&str; 2] = ["shelf", "cabinet"];
