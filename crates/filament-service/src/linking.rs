//! Linking custom spools to a catalog color (#123), once the person has chosen, value by value,
//! whose to keep where a spool's differs from the catalog's. Each spool's copy becomes the
//! catalog's, a value kept from the spool and a value only the spool has become its own, and the
//! link goes into its history.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::details::Difference;
use filament::details::differences;
use filament::details::kept;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details;
use crate::details::stored;
use crate::history::Change;
use crate::history::record;
use crate::link_suggest::Custom;
use crate::link_suggest::catalog_copy;
use crate::one_spool;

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
    spools: Vec<i64>,
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(sqlx::FromRow)]
struct Locked {
    id: Uuid,
    number: i64,
    details: sqlx::types::Json<details::Stored>,
    linked: bool,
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

/// Links one locked spool to the form's color, or refuses it.
async fn link_one(
    state: &AppState,
    change: &mut Change<'_>,
    spool: Locked,
    form: &Form,
) -> Result<(), Failure> {
    if spool.linked {
        return Err(Failure::Conflict(format!(
            "#{} is already linked to the catalog.",
            spool.number
        )));
    }
    let shown = spool.details.0.shown().ok_or_else(changed_since)?;
    let custom = Custom {
        number: spool.number,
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
    sqlx::query(
        "update spools set catalog_id = $2, details = $3, details_edited = $4 where id = $1",
    )
    .bind(spool.id)
    .bind(form.color_id)
    .bind(sqlx::types::Json(&copy))
    .bind(sqlx::types::Json(&edits))
    .execute(&mut **change)
    .await?;
    let detail = json!({
        "catalog_id": id,
        "catalog_version": state.catalog.version(),
        "kept": edits.keys().collect::<Vec<_>>(),
    });
    record(change, spool.id, "linked", detail).await?;
    Ok(())
}

/// `POST /api/filament/spools/link`: links the custom spools `spools` to catalog color
/// `color_id`, keeping, for each value that differs, the side `choices` names. It refuses a value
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
    let mut change = state.pool.begin().await?;
    let locked: Vec<Locked> = sqlx::query_as(concat!(
        "select s.id, s.number, ",
        stored!(),
        " as details, s.catalog_id is not null as linked, \
         s.starting_weight_grams::float8 as starting, s.bought_as from spools s \
         where s.number = any($1) order by s.number for update"
    ))
    .bind(&form.spools)
    .fetch_all(&mut *change)
    .await?;
    if let Some(missing) = form
        .spools
        .iter()
        .find(|number| !locked.iter().any(|spool| spool.number == **number))
    {
        return Err(Failure::NotFound(format!(
            "No spool has the number {missing}."
        )));
    }
    let mut numbers = Vec::new();
    for spool in locked {
        numbers.push(spool.number);
        link_one(&state, &mut change, spool, &form).await?;
    }
    change.commit().await?;
    let mut spools = Vec::new();
    for number in numbers {
        spools.extend(one_spool::load(&state.pool, number).await?);
    }
    Ok(Json(json!({ "spools": spools })).into_response())
}
