//! Suggesting a link for custom spools (#123): a custom spool whose brand, material, product and
//! colour name match a catalog color, by the rules the catalog build matches by, is suggested to
//! the person, who confirms it. Each suggestion carries the values that differ, for them to
//! choose between. Nothing is linked here.

use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::catalog::Catalog;
use filament::catalog::Named;
use filament::details::Details;
use filament::details::differences;
use filament::spool_code::SpoolCode;
use sea_query::{Expr, ExprTrait, Order, PostgresQueryBuilder, Query as SqlQuery, SelectStatement};
use sea_query_sqlx::SqlxBinder;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use sqlx::AssertSqlSafe;
use sqlx::types::Json as Stored;

use crate::AppState;
use crate::Failure;
use crate::details;
use crate::details::stored;
use crate::history::no_spool;
use crate::my_spools::ColorName;
use crate::my_spools::FilamentName;
use crate::spool_name::spool_name;

/// A custom spool as linking reads it: its code, its values with its edits, and what it needs
/// for the catalog's copy in its size.
#[derive(Debug, Clone)]
pub struct Custom {
    pub code: String,
    pub shown: Details,
    pub starting: f64,
    pub refill: bool,
}

/// The catalog color some custom spools match, and the values to choose between.
#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub color: ColorName,
    pub filament: FilamentName,
    /// The spools, by code, in the order they were added.
    pub spools: Vec<String>,
    /// One row for each value that differs, and each way it differs, with the spools it does.
    pub rows: Vec<Row>,
}

/// A value of the spools' that differs from the catalog's, by the key edits use.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub key: String,
    pub spool: Value,
    pub catalog: Value,
    pub spools: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct Found {
    code: String,
    details: Stored<details::Stored>,
    starting: f64,
    bought_as: String,
}

impl Found {
    fn custom(self) -> Option<Custom> {
        Some(Custom {
            code: self.code,
            shown: self.details.0.shown()?,
            starting: self.starting,
            refill: self.bought_as == "refill",
        })
    }
}

/// The custom spools linking reads, as [`Found`].
fn customs() -> SelectStatement {
    SqlQuery::select()
        .column(("s", "code"))
        .expr_as(Expr::cust(stored!()), "details")
        .expr_as(
            Expr::col(("s", "starting_weight_grams")).cast_as("float8"),
            "starting",
        )
        .column(("s", "bought_as"))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "catalog_id")).is_null())
        .order_by(("s", "number"), Order::Asc)
        .take()
}

/// The catalog color `spool` matches, if any.
fn matching(catalog: &Catalog, spool: &Details) -> Result<Option<String>, Failure> {
    Ok(catalog.matching_color(Named {
        brand: &spool.brand,
        material: &spool.filament.material,
        product: &spool.filament.name,
        color: &spool.color.name,
        hex: spool.color.hex.as_deref(),
    })?)
}

/// The catalog's copy of color `id` for `spool`, in its size. `None` when the catalog lacks it.
pub fn catalog_copy(
    catalog: &Catalog,
    id: &str,
    spool: &Custom,
) -> Result<Option<Details>, Failure> {
    let size = spool.shown.size.key();
    Ok(details::copy(
        catalog,
        id,
        size,
        spool.starting,
        spool.refill,
    )?)
}

/// The suggestion of catalog color `id` for `spools`, or `None` when the catalog lacks it.
pub fn suggestion(
    catalog: &Catalog,
    id: &str,
    spools: &[Custom],
) -> Result<Option<Suggestion>, Failure> {
    let Some(entry) = catalog.entry(id)? else {
        return Ok(None);
    };
    let mut rows: Vec<Row> = Vec::new();
    for spool in spools {
        let Some(copy) = catalog_copy(catalog, id, spool)? else {
            return Ok(None);
        };
        for difference in differences(&spool.shown, &copy) {
            let same = rows.iter_mut().find(|row| {
                row.key == difference.key
                    && row.spool == difference.spool
                    && row.catalog == difference.catalog
            });
            match same {
                Some(row) => row.spools.push(spool.code.clone()),
                None => rows.push(Row {
                    key: difference.key,
                    spool: difference.spool,
                    catalog: difference.catalog,
                    spools: vec![spool.code.clone()],
                }),
            }
        }
    }
    // Rows of one value sit together, in the order Edit details lists the values.
    let order: Vec<String> = rows.iter().map(|row| row.key.clone()).collect();
    rows.sort_by_key(|row| order.iter().position(|key| *key == row.key));
    Ok(Some(Suggestion {
        color: ColorName::from(&entry.color),
        filament: FilamentName::from(&entry.filament),
        spools: spools.iter().map(|spool| spool.code.clone()).collect(),
        rows,
    }))
}

/// `GET /api/filament/spools/links`: for My spools, the custom spools you have that match a
/// catalog color, one suggestion per color, in the order of their first added spool.
pub async fn list(State(state): State<AppState>) -> Result<Response, Failure> {
    let (sql, args) = customs()
        .and_where(Expr::col(("s", "archived_at")).is_null())
        .build_sqlx(PostgresQueryBuilder);
    let found: Vec<Found> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&state.pool)
        .await?;
    let mut groups: Vec<(String, Vec<Custom>)> = Vec::new();
    for spool in found.into_iter().filter_map(Found::custom) {
        let Some(id) = matching(&state.catalog, &spool.shown)? else {
            continue;
        };
        match groups.iter_mut().find(|(known, _)| *known == id) {
            Some((_, spools)) => spools.push(spool),
            None => groups.push((id, vec![spool])),
        }
    }
    let mut suggestions = Vec::new();
    for (id, spools) in groups {
        suggestions.extend(suggestion(&state.catalog, &id, &spools)?);
    }
    Ok(Json(suggestions).into_response())
}

/// The colour a person chose for a custom spool, instead of the one Prism3D would suggest.
#[derive(Debug, Deserialize)]
pub struct Chosen {
    color: Option<String>,
}

/// `GET /api/filament/spools/{code}/link`: the suggestion for one custom spool, used up or not,
/// or null when it is linked or matches no catalog color. With `color`, the rows for linking it to
/// that catalog color the person found instead: 409 for a linked spool, 422 for a color the catalog
/// lacks.
pub async fn one(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(chosen): Query<Chosen>,
) -> Result<Response, Failure> {
    let (sql, args) = SqlQuery::select()
        .expr(Expr::cust(stored!()))
        .from_as("spools", "s")
        .and_where(Expr::col(("s", "code")).eq(code.as_str()))
        .build_sqlx(PostgresQueryBuilder);
    let named: Option<Stored<details::Stored>> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&state.pool)
        .await?;
    let named = named.ok_or_else(no_spool)?;
    let (sql, args) = customs()
        .and_where(Expr::col(("s", "code")).eq(code.as_str()))
        .build_sqlx(PostgresQueryBuilder);
    let found: Option<Found> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&state.pool)
        .await?;
    let spool = found.and_then(Found::custom);
    if let Some(id) = chosen.color {
        let spool = spool.ok_or_else(|| {
            Failure::Conflict(format!(
                "Spool {} is already linked to the catalog.",
                spool_name(&code, &named.0)
            ))
        })?;
        let found = suggestion(&state.catalog, &id, std::slice::from_ref(&spool))?
            .ok_or_else(|| Failure::Refused("That color is not in the catalog.".to_string()))?;
        return Ok(Json(found).into_response());
    }
    let Some(spool) = spool else {
        return Ok(Json(Value::Null).into_response());
    };
    let suggested = match matching(&state.catalog, &spool.shown)? {
        Some(id) => suggestion(&state.catalog, &id, std::slice::from_ref(&spool))?,
        None => None,
    };
    Ok(Json(suggested).into_response())
}
