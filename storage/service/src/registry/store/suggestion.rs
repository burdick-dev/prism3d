use super::{
    Expr, ExprTrait, LOCATIONS, PostgresQueryBuilder, Query, RegistryError, SqliteQueryBuilder,
    SqlxBinder, Store, Uuid, edit_error,
};
use crate::registry::{LocationRevision, settings::Suggestion};

const INSTALLATION: &str = "storage_installation";

impl Store {
    pub(in crate::registry) async fn suggestion(
        &self,
    ) -> Result<Option<Suggestion>, RegistryError> {
        let query = Query::select()
            .columns([
                "initial_location",
                "suggested_location",
                "suggestion_revision",
            ])
            .from(INSTALLATION)
            .and_where(Expr::col("singleton").eq(1))
            .take();
        with_pool!(self, query, |pool, sql, args| {
            let row: Option<(Uuid, Option<Uuid>, Option<Uuid>)> =
                sqlx::query_as_with(sql, args).fetch_optional(pool).await?;
            // The initial ID is the first edit token. Once changed, even
            // returning to the initial destination issues a fresh revision.
            Ok(row.map(|(initial, location, revision)| Suggestion {
                id: location.unwrap_or(initial),
                revision: revision.unwrap_or(initial),
            }))
        })
    }

    pub(in crate::registry) async fn suggest(
        &self,
        id: Uuid,
        previous: Uuid,
        verified: LocationRevision,
    ) -> Result<(), RegistryError> {
        let current = Query::select()
            .expr(1)
            .from(LOCATIONS)
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("revision").eq(verified.0))
            .take();
        let update = Query::update()
            .table(INSTALLATION)
            .value("suggested_location", id)
            .value("suggestion_revision", Uuid::new_v4())
            .and_where(Expr::col("singleton").eq(1))
            .and_where(
                Expr::col("suggestion_revision")
                    .eq(previous)
                    .or(Expr::col("suggestion_revision")
                        .is_null()
                        .and(Expr::col("initial_location").eq(previous))),
            )
            .and_where(Expr::exists(current))
            .take();
        with_pool!(self, update, |pool, sql, args| {
            let saved = sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(edit_error)?;
            if saved.rows_affected() == 1 {
                Ok(())
            } else {
                Err(RegistryError::Conflict)
            }
        })
    }
}
