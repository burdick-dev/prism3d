use sea_query::{Expr, Func};

use crate::database::Engine;

pub(super) fn searxng_engines_json(engine: Engine) -> Expr {
    let column = Expr::col("engines");
    match engine {
        Engine::Postgres => Func::cust("to_json").arg(column).into(),
        Engine::Sqlite => column,
    }
}

pub(super) fn searxng_engines_value(engine: Engine, engines: &[String]) -> Expr {
    match engine {
        Engine::Postgres => Expr::val(engines.to_vec()),
        Engine::Sqlite => Expr::val(serde_json::Value::Array(
            engines
                .iter()
                .cloned()
                .map(serde_json::Value::String)
                .collect(),
        )),
    }
}

pub(super) fn postgres_check_attempt() -> Expr {
    Expr::cust("nextval('discover_check_attempt')")
}
