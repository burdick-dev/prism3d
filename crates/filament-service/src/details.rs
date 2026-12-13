//! Spools' own copies of the catalog (#123, custom spools): reading a spool's values, copying a
//! catalog color onto a new spool, and keeping linked spools' copies in step with the catalog the
//! service loaded. Every list and page reads a spool's values from here, never from the catalog.

use filament::catalog::Catalog;
use filament::catalog::Entry;
use filament::details::Details;
use filament::details::Edits;
use filament::details::SizeKey;
use filament::details::changed;
use filament::details::guess_size;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;

use crate::history;

/// A spool's copy and the values edited on it, as a query selects them with [`stored`].
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Stored {
    #[serde(default)]
    pub copy: Option<Details>,
    #[serde(default)]
    pub edited: Edits,
}

/// SQL for the column a query selects as [`Stored`], for a spool named `s`.
macro_rules! stored {
    () => {
        "jsonb_build_object('copy', s.details, 'edited', s.details_edited)"
    };
}
pub(crate) use stored;

impl Stored {
    /// The spool's values, its edits in place of the copied ones; `None` while it has no copy,
    /// as a spool whose color no loaded catalog has had. Edits are checked when they are made, so
    /// one that no longer fits is a fault: it is logged, and the copy is shown without it.
    pub fn shown(&self) -> Option<Details> {
        let copy = self.copy.as_ref()?;
        match copy.effective(&self.edited) {
            Ok(effective) => Some(effective.details),
            Err(error) => {
                tracing::error!(%error, "a spool's edited values do not fit its copy");
                Some(copy.clone())
            }
        }
    }

    /// The names and few values lists show.
    pub fn entry(&self) -> Option<Entry> {
        self.shown().map(|details| details.entry())
    }
}

/// The entry of a stored spool, for the readers that select [`stored`] as `details`.
pub fn entry(stored: &Json<Stored>) -> Option<Entry> {
    stored.0.entry()
}

/// The copy of catalog color `id` for a spool `starting` grams new, bought as a refill or not,
/// in the size the person chose or the one guessed, with the credit for its values. `None` when
/// the catalog lacks the color.
pub fn copy(
    catalog: &Catalog,
    id: &str,
    size: Option<SizeKey>,
    starting: f64,
    refill: bool,
) -> Result<Option<Details>, filament::catalog::Error> {
    let Some((filament, color)) = catalog.color(id)? else {
        return Ok(None);
    };
    let size = guess_size(&filament, &color, size, starting, refill);
    let mut details = Details::copy(&filament, &color, size, catalog.version());
    details.credit = catalog.credit(&details.sources())?;
    Ok(Some(details))
}

/// A linked spool as the refresh reads it.
#[derive(sqlx::FromRow)]
struct Linked {
    id: Uuid,
    catalog_id: String,
    details: Option<Json<Details>>,
    starting: f64,
    bought_as: String,
}

/// Any number, the same for every filament service, so two starting at once refresh in turn.
const REFRESH_LOCK: i64 = 0x5350_4f4f_4c43_4f50;

/// Fills or updates the copy of every spool linked to a catalog color, from `catalog`, when the
/// copy is missing or was taken from another catalog version. The size a copy names is found
/// again; a copy without one gets a guessed one. A spool whose color the catalog lacks is left as
/// it is, link and copy, as an older or empty catalog lacks colors a spool may have (ADR 0018).
/// A changed copy records `details_updated` with the fields that changed; values edited on a
/// spool are never touched. Answers how many copies were written.
pub async fn refresh(pool: &PgPool, catalog: &Catalog) -> Result<usize, String> {
    let failed = |error: &dyn std::fmt::Display| format!("spool details refresh failed: {error}");
    let mut transaction = pool.begin().await.map_err(|e| failed(&e))?;
    sqlx::query("select pg_advisory_xact_lock($1)")
        .bind(REFRESH_LOCK)
        .execute(&mut *transaction)
        .await
        .map_err(|e| failed(&e))?;
    let linked: Vec<Linked> = sqlx::query_as(
        "select id, catalog_id::text as catalog_id, details, \
         starting_weight_grams::float8 as starting, bought_as from spools \
         where catalog_id is not null \
         and (details is null or details->>'catalog_version' is distinct from $1) \
         order by number for update",
    )
    .bind(catalog.version())
    .fetch_all(&mut *transaction)
    .await
    .map_err(|e| failed(&e))?;
    let mut written = 0;
    for spool in linked {
        let before = spool.details.map(|details| details.0);
        let size = before.as_ref().and_then(|details| details.size.key());
        let refill = spool.bought_as == "refill";
        let Some(after) = copy(catalog, &spool.catalog_id, size, spool.starting, refill)
            .map_err(|e| failed(&e))?
        else {
            continue;
        };
        let fields = before.as_ref().map(|before| changed(before, &after));
        sqlx::query("update spools set details = $2 where id = $1")
            .bind(spool.id)
            .bind(Json(&after))
            .execute(&mut *transaction)
            .await
            .map_err(|e| failed(&e))?;
        written += 1;
        if let Some(fields) = fields.filter(|fields| !fields.is_empty()) {
            let detail = json!({ "fields": fields, "catalog_version": catalog.version() });
            history::record(&mut transaction, spool.id, "details_updated", detail)
                .await
                .map_err(|e| failed(&e))?;
        }
    }
    transaction.commit().await.map_err(|e| failed(&e))?;
    Ok(written)
}
