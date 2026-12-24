use sea_query::{Expr, ExprTrait, Query};
use uuid::Uuid;

use super::{Destination, LOCATIONS};
use crate::database::expressions::uuid;
use crate::database::{Transaction, query_tx};

pub(in crate::library::settings) async fn insert_s3(
    tx: &mut Transaction<'_>,
    name: String,
    destination: Destination,
    credentials: Vec<u8>,
) -> Result<Uuid, sqlx::Error> {
    let digest = destination.id("external");
    query_tx!(
        tx,
        Query::insert()
            .into_table(LOCATIONS)
            .columns([
                "id",
                "created_at",
                "name",
                "kind",
                "endpoint",
                "bucket",
                "region",
                "credentials",
                "bound_destination",
            ])
            .values_panic([
                uuid(tx.engine()),
                tx.now(),
                Expr::val(name),
                Expr::val("external"),
                Expr::val(destination.endpoint),
                Expr::val(destination.bucket),
                Expr::val(destination.region),
                Expr::val(credentials),
                Expr::val(digest.as_slice()),
            ])
            .returning_col("id"),
        query_scalar_with,
        fetch_one
    )
}

pub(in crate::library::settings) async fn insert_filesystem(
    tx: &mut Transaction<'_>,
    name: String,
    root: String,
    identity: Uuid,
) -> Result<Uuid, sqlx::Error> {
    query_tx!(
        tx,
        Query::insert()
            .into_table(LOCATIONS)
            .columns(["id", "created_at", "name", "kind", "root", "root_id"])
            .values_panic([
                uuid(tx.engine()),
                tx.now(),
                Expr::val(name),
                Expr::val("filesystem"),
                Expr::val(root),
                Expr::val(identity),
            ])
            .returning_col("id"),
        query_scalar_with,
        fetch_one
    )
}

pub(in crate::library::settings) async fn rotate(
    tx: &mut Transaction<'_>,
    id: Uuid,
    credentials: Vec<u8>,
) -> Result<(), sqlx::Error> {
    query_tx!(
        tx,
        Query::update()
            .table(LOCATIONS)
            .value("credentials", credentials)
            .and_where(Expr::col("id").eq(id)),
        query_with,
        execute
    )?;
    Ok(())
}

pub(in crate::library::settings) async fn rename(
    tx: &mut Transaction<'_>,
    id: Uuid,
    name: String,
) -> Result<(), sqlx::Error> {
    query_tx!(
        tx,
        Query::update()
            .table(LOCATIONS)
            .value("name", name)
            .and_where(Expr::col("id").eq(id)),
        query_with,
        execute
    )?;
    Ok(())
}
