use sea_query::{Expr, ExprTrait, LockType, SelectStatement};

use super::Engine;

pub fn now(engine: Engine) -> Expr {
    match engine {
        Engine::Postgres => Expr::current_timestamp(),
        Engine::Sqlite => Expr::cust("strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'"),
    }
}

pub fn uuid(engine: Engine) -> Expr {
    match engine {
        Engine::Postgres => crate::postgres::uuid(),
        Engine::Sqlite => Expr::cust(
            "unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)),2) \
             || substr('88889999AAAABBBB', instr('0123456789ABCDEF', \
                substr(hex(randomblob(1)), 1, 1)), 1) || substr(hex(randomblob(8)),2))",
        ),
    }
}

pub fn epoch(engine: Engine, value: Expr) -> Expr {
    match engine {
        Engine::Postgres => crate::postgres::epoch(value),
        // SQLite's fractional date functions round to milliseconds. Read the
        // stored six fractional digits separately for readings and history.
        Engine::Sqlite => Expr::cust_with_exprs(
            "CAST(strftime('%s', substr(?, 1, 19)) AS REAL) \
             + CAST(substr(?, 21, 6) AS REAL) / 1000000.0",
            [value.clone(), value],
        ),
    }
}

pub fn duration_seconds(engine: Engine, from: Expr, to: Expr) -> Expr {
    match engine {
        Engine::Postgres => crate::postgres::epoch(to.sub(from)),
        Engine::Sqlite => epoch(engine, to).sub(epoch(engine, from)),
    }
}

/// A SQLite writer took its lock before these preconditions were queried.
pub fn lock(statement: &mut SelectStatement, engine: Engine, lock: LockType) {
    if engine == Engine::Postgres {
        statement.lock(lock);
    }
}
