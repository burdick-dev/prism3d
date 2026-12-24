//! Custom spools (#123): the copy a spool the catalog does not have is stored with, built from
//! what Add a custom spool starts from and the values typed over it. A spool linked to no catalog
//! color always has one, so every list and page can read it.

use filament::details::Details;
use filament::details::SCHEMA;
use filament::details::SizeKey;
use filament::spool::Custom;
use filament::spool::Start;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use sqlx::types::Json;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::stored;

/// The copy of a custom spool in `size`: `custom`'s values over a catalog filament's, another
/// spool's, or none, linked to nothing.
pub async fn copy(
    state: &AppState,
    custom: &Custom,
    size: Option<SizeKey>,
) -> Result<Details, Failure> {
    let size = size.ok_or_else(|| {
        Failure::Refused("Choose its size: its weight, diameter and how it was bought.".to_string())
    })?;
    let base = start(state, custom.from.as_ref()).await?;
    base.custom(&custom.values, size).map_err(Failure::Refused)
}

/// The values a custom spool starts from: a catalog filament's, another spool's, or none.
pub async fn start(state: &AppState, from: Option<&Start>) -> Result<Details, Failure> {
    Ok(match from {
        None => Details {
            schema: SCHEMA,
            ..Details::default()
        },
        Some(Start::Filament(id)) => {
            let filament = state.catalog.filament(id)?.ok_or_else(|| {
                Failure::Refused("That filament is not in the catalog.".to_string())
            })?;
            let mut details = Details::of_filament(&filament, state.catalog.version());
            details.credit = state.catalog.credit(&details.sources())?;
            details
        }
        Some(Start::Spool(code)) => {
            let (sql, args) = Query::select()
                .expr(Expr::cust(stored!()))
                .from_as("spools", "s")
                .and_where(Expr::col(("s", "code")).eq(code.as_str()))
                .build_sqlx(PostgresQueryBuilder);
            let found: Option<Json<Stored>> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
                .fetch_optional(&state.pool)
                .await?;
            found.and_then(|stored| stored.0.shown()).ok_or_else(|| {
                Failure::Refused("That spool has no values to start from.".to_string())
            })?
        }
    })
}
