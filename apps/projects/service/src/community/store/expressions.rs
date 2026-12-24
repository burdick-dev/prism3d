use sea_query::{Expr, Func};

use crate::database::Engine;

pub(super) fn consent_deadline(engine: Engine, now: Expr) -> Expr {
    match engine {
        Engine::Postgres => Expr::cust_with_expr("$1 + interval '10 minutes'", now),
        // Apply the interval to the whole seconds, then retain SQLite's fixed-width
        // fractional part without passing it through strftime's millisecond codec.
        Engine::Sqlite => Expr::cust_with_exprs(
            "strftime('%Y-%m-%dT%H:%M:%S', substr(?, 1, 19), '+10 minutes') || substr(?, 20)",
            [now.clone(), now],
        ),
    }
}

pub(super) fn earlier_expiry(engine: Engine, expiry: Option<i64>) -> Expr {
    let function = match engine {
        Engine::Postgres => "least",
        Engine::Sqlite => "min",
    };
    // This expression is evaluated only with a supplied expiry and a saved
    // credential, whose expiry is non-null by the account constraint.
    Func::cust(function)
        .arg(Expr::col("expires_at"))
        .arg(expiry)
        .into()
}
