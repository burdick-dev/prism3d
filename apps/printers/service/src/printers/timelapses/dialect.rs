//! SQL expressions for the places where the two engines differ.

use sea_query::{Expr, ExprTrait, Func, extension::postgres::PgExpr};

use crate::{database::Engine, postgres};

pub(super) fn basename(engine: Engine, name: Expr) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("regexp_replace")
            .args([name, Expr::val(r"^.*[/\\]"), Expr::val("")])
            .into(),
        // Work from the first slash to the last, including Windows paths.
        Engine::Sqlite => Expr::cust_with_expr(
            "(with recursive path(rest) as (
                select replace(?, char(92), '/') union all
                select substr(rest, instr(rest, '/') + 1) from path where instr(rest, '/') > 0
              ) select rest from path where instr(rest, '/') = 0)",
            name,
        ),
    }
}

pub(super) fn floor_seconds(engine: Engine, time: Expr) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("floor")
            .arg(postgres::epoch_numeric(time))
            .cast_as("bigint"),
        Engine::Sqlite => whole_seconds(time),
    }
}

pub(super) fn ceil_seconds(engine: Engine, time: Expr) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("ceil")
            .arg(postgres::epoch_numeric(time))
            .cast_as("bigint"),
        Engine::Sqlite => whole_seconds(time.clone()).add(micros(time).ne("000000")),
    }
}

pub(super) fn choice_entries(engine: Engine) -> &'static str {
    match engine {
        Engine::Postgres => "jsonb_array_elements",
        Engine::Sqlite => "json_each",
    }
}

pub(super) fn choice_text(engine: Engine, alias: &'static str, field: &'static str) -> Expr {
    match engine {
        Engine::Postgres => Expr::col(alias).cast_json_field(field),
        Engine::Sqlite => Func::cust("json_extract")
            .args([Expr::col((alias, "value")), Expr::val(format!("$.{field}"))])
            .into(),
    }
}

fn whole_seconds(time: Expr) -> Expr {
    Expr::cust_with_expr("unixepoch(substr(?, 1, 19))", time)
}

fn micros(time: Expr) -> Expr {
    // SQLite's date functions round near the second boundary. Read the six
    // canonical digits directly instead of rounding the job's file cutoff.
    Expr::cust_with_expr("substr(?, 21, 6)", time)
}
