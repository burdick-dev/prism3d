//! Dialect expressions for Prusa's database clock, membership and poll policy.

use printer_service::database::Engine;
use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgFunc};
use uuid::Uuid;

pub(super) fn after(engine: Engine, now: Expr, seconds: impl Into<Expr>) -> Expr {
    match engine {
        Engine::Postgres => now.add(Expr::cust("interval '1 second'").mul(seconds)),
        Engine::Sqlite => {
            // SQLite's date functions only retain milliseconds. Shift the
            // whole seconds and keep the transaction clock's exact fraction.
            Expr::cust_with_exprs(
                "(strftime('%Y-%m-%dT%H:%M:%S', substr(?, 1, 19), printf('%+d seconds', ?)) \
                   || substr(?, 20))",
                [now.clone(), seconds.into(), now],
            )
        }
    }
}

// Keep one parameter regardless of list size (including an empty array).
// Decode the SQLite candidates to BLOBs so the indexed column stays native.
pub(super) fn matches_id(engine: Engine, column: Expr, values: Vec<Uuid>) -> Expr {
    match engine {
        Engine::Postgres => column.eq(PgFunc::any(values)),
        Engine::Sqlite => column.in_subquery(
            Query::select()
                .expr(Func::cust("unhex").arg(Expr::col(("candidate", "value"))))
                .from_function(
                    Func::cust("json_each").arg(serde_json::json!(
                        values
                            .iter()
                            .map(|id| id.simple().to_string())
                            .collect::<Vec<_>>()
                    )),
                    "candidate",
                )
                .take(),
        ),
    }
}

pub(super) fn matches_hardware(engine: Engine, column: Expr, values: Vec<Vec<u8>>) -> Expr {
    // One bind per digest is bounded by the provider page limit.
    match engine {
        Engine::Postgres => column.eq(PgFunc::any(values)),
        Engine::Sqlite => column.is_in(values),
    }
}

// The Machines baseline defines this function over a whole prusa_accounts row.
pub(super) const POLL_ACCOUNT: &str = "a";

pub(super) fn poll_ready(engine: Engine, now: Expr) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("prusa_poll_ready")
            .arg(Expr::col(POLL_ACCOUNT))
            .into(),
        Engine::Sqlite => Expr::col((POLL_ACCOUNT, "check_id"))
            .is_null()
            .or(Expr::col((POLL_ACCOUNT, "check_until")).lt(now.clone()))
            .and(
                Expr::col((POLL_ACCOUNT, "poll_retry_at"))
                    .is_null()
                    .or(Expr::col((POLL_ACCOUNT, "poll_retry_at")).lte(now)),
            ),
    }
}

pub(super) fn cap_failures(engine: Engine, max: i32) -> Expr {
    least(engine, Expr::val(max), Expr::col("poll_failures").add(1))
}

fn least(engine: Engine, a: Expr, b: Expr) -> Expr {
    match engine {
        Engine::Postgres => Func::least([a, b]),
        Engine::Sqlite => Func::cust("min").args([a, b]),
    }
    .into()
}

fn greatest(engine: Engine, a: Expr, b: Expr) -> Expr {
    match engine {
        Engine::Postgres => Func::greatest([a, b]),
        Engine::Sqlite => Func::cust("max").args([a, b]),
    }
    .into()
}

pub(super) fn poll_retry_at(engine: Engine, now: Expr, minimum_seconds: i64) -> Expr {
    const FIRST_RETRY_SECONDS: i32 = 60;
    const MAX_EXPONENTIAL_SECONDS: i32 = 600;
    let exponential = least(
        engine,
        Expr::val(MAX_EXPONENTIAL_SECONDS),
        Expr::val(FIRST_RETRY_SECONDS).left_shift(Expr::col("poll_failures")),
    );
    let delay = greatest(engine, Expr::val(minimum_seconds), exponential);
    let deadline = Expr::col("poll_retry_at");
    // PostgreSQL GREATEST ignores a null existing deadline.
    let deadline = match engine {
        Engine::Postgres => deadline,
        Engine::Sqlite => Func::coalesce([deadline, Expr::val("")]).into(),
    };
    greatest(engine, deadline, after(engine, now, delay))
}
