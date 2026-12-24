//! Linking custom spools to a catalog color (#123), once the person has chosen, value by value,
//! whose to keep where a spool's differs from the catalog's. Each spool's copy becomes the
//! catalog's, a value kept from the spool and a value only the spool has become its own, and the
//! link goes into its history.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::details::Details;
use filament::details::Difference;
use filament::details::Edits;
use filament::details::differences;
use filament::details::kept;
use filament::spool_code::SpoolCode;
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use sqlx::types::Json as StoredJson;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::database::{Engine, Transaction, query_tx};
use crate::details;
use crate::history::{self, Change};
use crate::link_suggest::Custom;
use crate::link_suggest::catalog_copy;
use crate::one_spool;
use crate::spool_name::spool_name;

/// The most spools one link takes, as Add a spool adds at most.
const MOST: usize = 50;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Keep {
    Spool,
    Catalog,
}

/// The person's choice for one row the suggestion listed: the key, the spool's value and the
/// catalog's, and whose to keep.
#[derive(Debug, Deserialize)]
struct Choice {
    key: String,
    spool: Value,
    catalog: Value,
    keep: Keep,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    color_id: Uuid,
    spools: Vec<SpoolCode>,
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(sqlx::FromRow)]
struct Locked {
    id: Uuid,
    code: String,
    details: StoredJson<details::Stored>,
    linked: bool,
    to_choose: bool,
    starting: f64,
    bought_as: String,
}

fn changed_since() -> Failure {
    Failure::Conflict("These spools changed since you looked. Review the values again.".to_string())
}

/// The choice for `difference`, or a conflict when the person was not asked about it.
fn choice<'a>(choices: &'a [Choice], difference: &Difference) -> Result<&'a Choice, Failure> {
    choices
        .iter()
        .find(|choice| {
            choice.key == difference.key
                && choice.spool == difference.spool
                && choice.catalog == difference.catalog
        })
        .ok_or_else(changed_since)
}

#[derive(Serialize)]
struct Link {
    id: Uuid,
    details: Details,
    edited: Edits,
    event: Value,
}

/// Checks a locked spool against the form and works out the link to store.
fn prepare_link(state: &AppState, spool: &Locked, form: &Form) -> Result<Link, Failure> {
    if spool.linked {
        return Err(Failure::Conflict(format!(
            "Spool {} is already linked to the catalog.",
            spool_name(&spool.code, &spool.details.0)
        )));
    }
    if spool.to_choose {
        return chosen(state, spool, form);
    }
    let shown = spool.details.0.shown().ok_or_else(changed_since)?;
    let custom = Custom {
        code: spool.code.clone(),
        shown,
        starting: spool.starting,
        refill: spool.bought_as == "refill",
    };
    let id = form.color_id.to_string();
    let copy = catalog_copy(&state.catalog, &id, &custom)?
        .ok_or_else(|| Failure::Refused("That color is not in the catalog.".to_string()))?;
    for difference in differences(&custom.shown, &copy) {
        choice(&form.choices, &difference)?;
    }
    let edits = kept(&custom.shown, &copy, |difference| {
        choice(&form.choices, difference).is_ok_and(|choice| matches!(choice.keep, Keep::Spool))
    });
    copy.effective(&edits)
        .and_then(|effective| effective.details.checked())
        .map_err(Failure::Refused)?;
    let event = json!({
        "catalog_id": id,
        "catalog_version": state.catalog.version(),
        "kept": edits.keys().collect::<Vec<_>>(),
    });
    Ok(Link {
        id: spool.id,
        details: copy,
        edited: edits,
        event,
    })
}

/// The link of a spool whose filament was to be chosen: the catalog's copy in the size its weight
/// and how it was bought suggest. It has no values of its own to keep.
fn chosen(state: &AppState, spool: &Locked, form: &Form) -> Result<Link, Failure> {
    let id = form.color_id.to_string();
    let refill = spool.bought_as == "refill";
    let copy = details::copy(&state.catalog, &id, None, spool.starting, refill)?
        .ok_or_else(|| Failure::Refused("That color is not in the catalog.".to_string()))?;
    Ok(Link {
        id: spool.id,
        details: copy,
        edited: Edits::default(),
        event: json!({
            "catalog_id": id,
            "catalog_version": state.catalog.version(),
            "kept": [],
            "chosen": true,
        }),
    })
}

/// Expand the PostgreSQL JSON recordset and write history from exactly the rows updated,
/// in spool order, in the transaction holding the spools.
async fn store_links(change: &mut Change<'_>, color: Uuid, links: &[Link]) -> Result<(), Failure> {
    let Transaction::Postgres(pg) = change else {
        return store_sqlite_links(change, color, links).await;
    };
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query(
        "with linked as ( \
             update spools s set catalog_id = $1, details = l.details, details_edited = l.edited, \
             to_choose = null \
             from jsonb_to_recordset($2) as l(id uuid, details jsonb, edited jsonb, event jsonb) \
             where s.id = l.id returning s.id, s.number, l.event \
         ) \
         insert into spool_events (id, spool_id, kind, detail) \
         select gen_random_uuid(), id, 'linked', event from linked order by number",
    )
    .bind(color)
    .bind(StoredJson(links))
    .execute(&mut **pg)
    .await?;
    Ok(())
}

async fn store_sqlite_links(
    change: &mut Change<'_>,
    color: Uuid,
    links: &[Link],
) -> Result<(), Failure> {
    // The locked rows arrive in spool order; history follows only successful updates.
    for link in links {
        let details = serde_json::to_value(&link.details)
            .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
        let edited = serde_json::to_value(&link.edited)
            .map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
        let statement = Query::update()
            .table("spools")
            .value("catalog_id", color)
            .value("details", details)
            .value("details_edited", edited)
            .value("to_choose", None::<Value>)
            .and_where(Expr::col("id").eq(link.id))
            .take();
        let updated = query_tx!(change, statement, query_with, execute)?;
        if updated.rows_affected() > 0 {
            history::record(change, link.id, "linked", link.event.clone()).await?;
        }
    }
    Ok(())
}

async fn lock_spools(change: &mut Change<'_>, codes: &[&str]) -> sqlx::Result<Vec<Locked>> {
    let engine = change.engine();
    let details = crate::database::expressions::stored_spool(engine);
    let requested = crate::database::expressions::in_array(
        engine,
        Expr::col(("s", "code")),
        codes.iter().map(ToString::to_string).collect(),
    );
    let mut statement = Query::select();
    statement
        .columns([("s", "id"), ("s", "code")])
        .expr_as(details, "details")
        .expr_as(Expr::col(("s", "catalog_id")).is_not_null(), "linked")
        .expr_as(Expr::col(("s", "to_choose")).is_not_null(), "to_choose")
        .expr_as(
            Expr::col(("s", "starting_weight_grams")).cast_as("float8"),
            "starting",
        )
        .column(("s", "bought_as"))
        .from_as("spools", "s")
        .and_where(requested)
        .order_by(("s", "number"), Order::Asc);
    if change.engine() == Engine::Postgres {
        statement.lock(LockType::Update);
    }
    query_tx!(change, statement, query_as_with, fetch_all)
}

/// `POST /api/filament/spools/link`: links the custom spools `spools` to catalog color
/// `color_id`, keeping, for each value that differs, the side `choices` names. A spool whose
/// filament is to be chosen takes the catalog's values, with no choices. It refuses a value
/// the person was not asked about, so a spool changed since is reviewed again.
pub async fn link(
    State(state): State<AppState>,
    form: Result<Json<Form>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(form) = form?;
    if form.spools.is_empty() || form.spools.len() > MOST {
        return Err(Failure::Refused(format!(
            "Choose 1 to {MOST} spools to link."
        )));
    }
    let codes: Vec<&str> = form.spools.iter().map(|code| code.as_str()).collect();
    let mut change = state.pool.begin().await?;
    let locked = lock_spools(&mut change, &codes).await?;
    if let Some(missing) = form
        .spools
        .iter()
        .find(|code| !locked.iter().any(|spool| spool.code == code.as_str()))
    {
        return Err(Failure::NotFound(format!(
            "No spool has the code {missing}."
        )));
    }
    let links = locked
        .iter()
        .map(|spool| prepare_link(&state, spool, &form))
        .collect::<Result<Vec<_>, _>>()?;
    store_links(&mut change, form.color_id, &links).await?;
    change.commit().await?;
    let spools = one_spool::load_many(&state, &codes).await?;
    Ok(Json(json!({ "spools": spools })).into_response())
}
