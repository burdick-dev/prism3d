//! PostgreSQL expressions for the database clock, array binds and poll policy.

use sea_query::{Expr, ExprTrait, Func, extension::postgres::PgFunc};

pub(super) fn after(seconds: impl Into<Expr>) -> Expr {
    Expr::current_timestamp().add(Expr::cust("interval '1 second'").mul(seconds))
}

// Keep one parameter regardless of the list size (including an empty array).
pub(super) fn matches_any(column: Expr, values: impl Into<Expr>) -> Expr {
    column.eq(PgFunc::any(values))
}

// The Machines baseline defines this function over a whole prusa_accounts row.
pub(super) const POLL_ACCOUNT: &str = "a";

pub(super) fn poll_ready() -> Expr {
    Func::cust("prusa_poll_ready")
        .arg(Expr::col(POLL_ACCOUNT))
        .into()
}

pub(super) fn poll_retry_at(minimum_seconds: i64) -> Expr {
    const FIRST_RETRY_SECONDS: i32 = 60;
    const MAX_EXPONENTIAL_SECONDS: i32 = 600;
    let exponential = Func::least([
        Expr::val(MAX_EXPONENTIAL_SECONDS),
        Expr::val(FIRST_RETRY_SECONDS).left_shift(Expr::col("poll_failures")),
    ]);
    let delay = Func::greatest([Expr::val(minimum_seconds), exponential.into()]);
    // PostgreSQL GREATEST ignores a null existing deadline.
    Func::greatest([Expr::col("poll_retry_at"), after(delay)]).into()
}
