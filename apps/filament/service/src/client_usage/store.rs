use rust_decimal::Decimal;
use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use sqlx::types::Json;
use uuid::Uuid;

use super::{Print, Report};
use crate::database::{Engine, now, query_tx};
use crate::details::Stored;
use crate::history::Change;

const REPORTS: &str = "client_usage_reports";
const PRINTS: &str = "client_prints";

pub(super) async fn spool_details(change: &mut Change<'_>, id: Uuid) -> sqlx::Result<Stored> {
    let details = crate::database::expressions::stored_spool(change.engine());
    let details: Json<Stored> = query_tx!(
        &mut *change,
        Query::select()
            .expr(details)
            .from_as("spools", "s")
            .and_where(Expr::col(("s", "id")).eq(id)),
        query_scalar_with,
        fetch_one
    )?;
    Ok(details.0)
}

/// A report previously sent under this client and report id, with the original unit and amount.
type Sent = (Uuid, f64, String, Option<String>);

pub(super) async fn sent(
    change: &mut Change<'_>,
    client: Uuid,
    id: &str,
) -> sqlx::Result<Option<Sent>> {
    query_tx!(
        &mut *change,
        Query::select()
            .columns(["spool_id", "amount", "amount_unit", "print_ref"])
            .from(REPORTS)
            .and_where(Expr::col("client_id").eq(client))
            .and_where(Expr::col("report_ref").eq(id)),
        query_as_with,
        fetch_optional
    )
}

pub(super) async fn keep(
    change: &mut Change<'_>,
    (client, id): (Uuid, &str),
    spool: Uuid,
    grams: Decimal,
    report: &Report,
) -> sqlx::Result<bool> {
    let (amount, unit) = report.amount.sent();
    Ok(query_tx!(
        &mut *change,
        Query::insert()
            .into_table(REPORTS)
            .columns([
                "client_id",
                "report_ref",
                "spool_id",
                "grams",
                "amount",
                "amount_unit",
                "print_ref",
            ])
            .values([
                Expr::val(client),
                Expr::val(id),
                Expr::val(spool),
                Expr::val(grams),
                Expr::val(amount),
                Expr::val(unit),
                Expr::val(report.print.as_ref().map(|print| print.id.as_str())),
            ])
            .expect("each usage report column has one value")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
        query_with,
        execute
    )?
    .rows_affected()
        == 1)
}

/// Adds `grams`, of which `taken` came off the spool, to the client's print on it.
pub(super) async fn add_to_print(
    change: &mut Change<'_>,
    (client, print): (Uuid, &Print),
    spool: Uuid,
    (grams, taken): (Decimal, Decimal),
) -> sqlx::Result<()> {
    let engine = change.engine();
    let id = match engine {
        Engine::Postgres => Func::cust("gen_random_uuid").into(),
        Engine::Sqlite => Expr::val(Uuid::new_v4()),
    };
    let total = |col| {
        grams_at_scale(
            engine,
            Expr::col((PRINTS, col)).add(Expr::col(("excluded", col))),
        )
    };
    let prefer_new = |col| Func::coalesce([Expr::col(("excluded", col)), Expr::col((PRINTS, col))]);
    query_tx!(
        &mut *change,
        Query::insert()
            .into_table(PRINTS)
            .columns([
                "id",
                "client_id",
                "print_ref",
                "spool_id",
                "name",
                "printer",
                "outcome",
                "grams",
                "taken",
            ])
            .values([
                id,
                Expr::val(client),
                Expr::val(print.id.as_str()),
                Expr::val(spool),
                Expr::val(print.name.as_deref()),
                Expr::val(print.printer.as_deref()),
                Expr::val(print.outcome.as_deref()),
                Expr::val(grams),
                Expr::val(taken),
            ])
            .expect("each print column has one value")
            .on_conflict(
                OnConflict::columns(["client_id", "print_ref", "spool_id"])
                    .value("grams", total("grams"))
                    .value("taken", total("taken"))
                    .value("name", prefer_new("name"))
                    .value("printer", prefer_new("printer"))
                    .value("outcome", prefer_new("outcome"))
                    .value("updated_at", now(engine))
                    .to_owned(),
            ),
        query_with,
        execute
    )?;
    Ok(())
}

pub(super) async fn deduct(
    change: &mut Change<'_>,
    spool: Uuid,
    taken: Decimal,
) -> sqlx::Result<()> {
    let remaining = grams_at_scale(
        change.engine(),
        Expr::col("remaining_weight_grams").sub(taken),
    );
    query_tx!(
        &mut *change,
        Query::update()
            .table("spools")
            .value("remaining_weight_grams", remaining)
            .and_where(Expr::col("id").eq(spool)),
        query_with,
        execute
    )?;
    Ok(())
}

fn grams_at_scale(engine: Engine, grams: Expr) -> Expr {
    match engine {
        Engine::Postgres => grams,
        Engine::Sqlite => Func::round_with_precision(grams, Expr::Constant(3.into())).into(),
    }
}
