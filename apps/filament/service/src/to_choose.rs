//! Choose filament for a spool whose filament is still to be chosen (ADR 0026): the catalog colors
//! it likely is, as the invoice review found them. Choosing one links the spool
//! (`POST /api/filament/spools/link`); the rest of the spool stays as it is.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::catalog::Catalog;
use filament::catalog::ColorChoice;
use filament::spool::ToChoose;
use filament::spool_code::SpoolCode;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use sqlx::{AssertSqlSafe, PgPool, types::Json as Stored};

use crate::AppState;
use crate::Failure;
use crate::history::no_spool;

#[derive(Debug, Serialize)]
struct Choices {
    /// The name the seller gave it.
    name: String,
    /// The likely colors the catalog still has, in the order they were found.
    candidates: Vec<ColorChoice>,
    /// The catalog's credit, for the names and colors shown (ADR 0016).
    attribution: Option<String>,
}

/// The likely colors of `to_choose` that `catalog` has, each once, where it first comes: two ids,
/// or an id and an alias for it, name one color.
fn candidates(catalog: &Catalog, to_choose: &ToChoose) -> Result<Vec<ColorChoice>, Failure> {
    let mut colors: Vec<ColorChoice> = Vec::new();
    for id in &to_choose.candidates {
        let found = catalog.color_choice(&id.to_string())?;
        colors.extend(found.filter(|color| colors.iter().all(|seen| seen.id != color.id)));
    }
    Ok(colors)
}

/// `GET /api/filament/spools/{code}/choices`: what a spool whose filament is to be chosen was sold
/// as, and the catalog colors it likely is. A conflict once its filament is chosen.
pub async fn choices(
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
) -> Result<Response, Failure> {
    let found = stored_choices(&state.pool, &code).await?;
    let to_choose = found
        .ok_or_else(no_spool)?
        .ok_or_else(|| Failure::Conflict("This spool's filament is already chosen.".to_string()))?;
    let candidates = candidates(&state.catalog, &to_choose.0)?;
    Ok(Json(Choices {
        name: to_choose.0.name,
        candidates,
        attribution: state.catalog.attribution().map(str::to_string),
    })
    .into_response())
}

async fn stored_choices(
    pool: &PgPool,
    code: &str,
) -> sqlx::Result<Option<Option<Stored<ToChoose>>>> {
    let (sql, args) = Query::select()
        .column("to_choose")
        .from("spools")
        .and_where(Expr::col("code").eq(code))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}
