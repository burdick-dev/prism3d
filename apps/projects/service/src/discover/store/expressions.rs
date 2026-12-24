use sea_query::{Expr, Func};

use crate::database::Engine;

pub(super) fn searxng_engines_json(engine: Engine) -> Expr {
    let column = Expr::col("engines");
    match engine {
        Engine::Postgres => Func::cust("to_json").arg(column).into(),
        Engine::Sqlite => column,
    }
}

pub(super) fn searxng_engines_value(engine: Engine, engines: &[String]) -> sqlx::Result<Expr> {
    match engine {
        Engine::Postgres => Ok(Expr::val(engines.to_vec())),
        Engine::Sqlite => serde_json::to_value(engines)
            .map(Expr::val)
            .map_err(|error| sqlx::Error::Encode(Box::new(error))),
    }
}

pub(super) fn postgres_check_attempt() -> Expr {
    Expr::cust("nextval('discover_check_attempt')")
}
