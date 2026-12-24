//! Small SQL dialect differences in otherwise shared Projects queries.

use chrono::{TimeDelta, Utc};
use sea_query::{BinOper, Expr, ExprTrait, Func, Query, UnionType};

use super::Engine;

pub(crate) fn uuid(engine: Engine) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("gen_random_uuid").into(),
        Engine::Sqlite => Expr::cust(
            "unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2) ||
             substr('89AB', (random() & 3) + 1, 1) || substr(hex(randomblob(8)), 2))",
        ),
    }
}

pub(crate) fn now(engine: Engine) -> Expr {
    match engine {
        Engine::Postgres => Expr::current_timestamp(),
        Engine::Sqlite => Expr::val(Utc::now()),
    }
}

pub(crate) fn clock(engine: Engine) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("clock_timestamp").into(),
        Engine::Sqlite => now(engine),
    }
}

pub(crate) fn after_hours(engine: Engine, hours: i32) -> Expr {
    match engine {
        Engine::Postgres => {
            now(engine).add(Expr::cust_with_expr("make_interval(hours => $1)", hours))
        }
        Engine::Sqlite => Expr::val(Utc::now() + TimeDelta::hours(i64::from(hours))),
    }
}

pub(crate) fn epoch_seconds(engine: Engine, time: Expr) -> Expr {
    match engine {
        Engine::Postgres => Expr::cust_with_expr("floor(extract(epoch from $1))::bigint", time),
        Engine::Sqlite => Expr::cust_with_expr("unixepoch(substr(?, 1, 19))", time),
    }
}

pub(crate) fn epoch_micros(engine: Engine, time: Expr) -> Expr {
    match engine {
        Engine::Postgres => {
            Expr::cust_with_expr("(extract(epoch from $1) * 1000000)::bigint", time)
        }
        Engine::Sqlite => Expr::cust_with_exprs(
            "(unixepoch(substr(?, 1, 19)) * 1000000 + cast(substr(?, 21, 6) as integer))",
            [time.clone(), time],
        ),
    }
}

pub(crate) fn json_text(_engine: Engine, json: Expr, key: &'static str) -> Expr {
    // The ->> operator is available on both. A bound key can trigger the
    // ambiguous integer/text overload on Postgres, so type it explicitly.
    json.binary(BinOper::Custom("->>"), Expr::val(key).cast_as("text"))
}

pub(crate) fn json_uuid(engine: Engine, uuid: Expr) -> Expr {
    match engine {
        Engine::Postgres => uuid,
        Engine::Sqlite => Expr::cust_with_exprs(
            "case when ? is not null then lower(
                substr(hex(?), 1, 8) || '-' || substr(hex(?), 9, 4) || '-' ||
                substr(hex(?), 13, 4) || '-' || substr(hex(?), 17, 4) || '-' ||
                substr(hex(?), 21, 12)
            ) end",
            std::iter::repeat_n(uuid, 6),
        ),
    }
}

pub(crate) fn json_timestamp(engine: Engine, time: Expr) -> Expr {
    match engine {
        Engine::Postgres => time,
        Engine::Sqlite => Expr::cust_with_expr(
            "(rtrim(rtrim(substr(?, 1, 26), '0'), '.') || '+00:00')",
            time,
        ),
    }
}

pub(crate) fn folded(engine: Engine, name: impl Into<Expr>) -> Expr {
    match engine {
        Engine::Postgres => Func::lower(name).into(),
        Engine::Sqlite => Expr::cust_with_expr("(? collate projects_fold)", name),
    }
}

pub(crate) fn same_json(engine: Engine, left: Expr, right: Expr) -> Expr {
    match engine {
        Engine::Postgres => left.binary(BinOper::Custom("IS NOT DISTINCT FROM"), right),
        // Array positions are part of the path. SQL NULL has no rows, unlike
        // JSON null. As with jsonb, object key order and numeric spelling do
        // not affect the identity of the document.
        Engine::Sqlite => json_difference(left.clone(), right.clone())
            .or(json_difference(right, left))
            .not(),
    }
}

fn json_difference(left: Expr, right: Expr) -> Expr {
    let members = |json| {
        let kind = Expr::col("type");
        Query::select()
            .columns(["fullkey", "atom"])
            .expr(Expr::case(kind.clone().is_in(["integer", "real"]), "number").finally(kind))
            .from_function(Func::cust("json_tree").arg(json), "member")
            .take()
    };
    Expr::exists(
        members(left)
            .union(UnionType::Except, members(right))
            .take(),
    )
}
