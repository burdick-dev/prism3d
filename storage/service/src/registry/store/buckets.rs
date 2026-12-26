use super::{
    BINDING_COLUMNS, Binding, DETAIL_COLUMNS, LOCATIONS, Store, binding_insert, edit_error,
};
use super::{
    Expr, ExprTrait, Location, PostgresQueryBuilder, Query, RegistryError, SqliteQueryBuilder,
    SqlxBinder, Uuid,
};

impl Store {
    /// Remove just this unconfirmed claim after proof no marker PUT began.
    pub(in crate::registry) async fn cancel_bucket_claim(
        &self,
        binding: &Binding,
    ) -> Result<(), RegistryError> {
        let mut delete = Query::delete();
        delete
            .from_table(LOCATIONS)
            .and_where(Expr::col("id").eq(binding.id))
            .and_where(Expr::col("revision").eq(binding.revision))
            .and_where(Expr::col("bucket_ready").eq(false));
        with_pool!(self, delete, |pool, sql, args| {
            let changed = sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(edit_error)?;
            if changed.rows_affected() != 1 {
                return Err(RegistryError::Conflict);
            }
        });
        Ok(())
    }

    /// Claim the address and marker before touching the remote namespace.
    pub(in crate::registry) async fn claim_bucket(
        &self,
        binding: &Binding,
    ) -> Result<(), RegistryError> {
        let mut insert = Query::insert();
        binding_insert(&mut insert, binding);
        with_pool!(self, insert, |pool, sql, args| {
            sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(edit_error)?;
        });
        Ok(())
    }

    pub(in crate::registry) async fn confirm_bucket(
        &self,
        binding: &Binding,
    ) -> Result<Location, RegistryError> {
        let mut update = Query::update();
        update
            .table(LOCATIONS)
            .value("bucket_ready", true)
            .and_where(Expr::col("id").eq(binding.id))
            .and_where(Expr::col("revision").eq(binding.revision))
            .and_where(Expr::col("bucket_ready").eq(false))
            .returning(
                Query::returning().columns(BINDING_COLUMNS.into_iter().chain(DETAIL_COLUMNS)),
            );
        self.fetch(&update)
            .await?
            .map(Binding::location)
            .ok_or(RegistryError::Conflict)
    }

    pub(in crate::registry) async fn rotate_bucket(
        &self,
        binding: &Binding,
        ciphertext: Vec<u8>,
    ) -> Result<Location, RegistryError> {
        let mut update = Query::update();
        update
            .table(LOCATIONS)
            .value("bucket_credentials", ciphertext)
            .value("revision", Uuid::new_v4())
            .and_where(Expr::col("id").eq(binding.id))
            .and_where(Expr::col("revision").eq(binding.revision))
            .and_where(Expr::col("bucket_ready").eq(true))
            .returning(
                Query::returning().columns(BINDING_COLUMNS.into_iter().chain(DETAIL_COLUMNS)),
            );
        self.fetch(&update)
            .await?
            .map(Binding::location)
            .ok_or(RegistryError::Conflict)
    }
}
