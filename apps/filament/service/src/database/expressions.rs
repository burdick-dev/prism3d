//! Dialect expressions used by Filament's stores.

use sea_query::{
    BinOper, Expr, ExprTrait, Func, Query, Value, ValueType, extension::postgres::PgExpr,
};
use serde::Serialize;
use uuid::Uuid;

use super::Engine;

/// The copied and edited spool details, selecting from the store's `s` alias.
pub(crate) fn stored_spool(engine: Engine) -> Expr {
    match engine {
        Engine::Postgres => Expr::cust(
            "jsonb_build_object('copy', s.details, 'edited', s.details_edited, \
             'to_choose', s.to_choose)",
        ),
        Engine::Sqlite => Expr::cust(
            "json_object('copy', json(s.details), 'edited', json(s.details_edited), \
             'to_choose', json(s.to_choose))",
        ),
    }
}

/// The displayed place name given its saved name, printer label and printer name.
pub(crate) fn place_name(engine: Engine, [name, label, printer]: [Expr; 3]) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("place_name").args([name, label, printer]).into(),
        Engine::Sqlite => {
            Expr::cust_with_exprs("coalesce(? || ' ' || ?, ?)", [printer, label, name])
        }
    }
}

/// The place caption given name, grid columns and rows, spot column and row, and AMS position.
pub(crate) fn spot_text(
    engine: Engine,
    [name, columns, rows, column, row, position]: [Expr; 6],
) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("spot_text")
            .args([name, columns, rows, column, row, position])
            .into(),
        Engine::Sqlite => Expr::case(columns.clone().eq(1).and(rows.eq(1)), name.clone())
            .case(
                position.clone().is_not_null(),
                Expr::cust_with_exprs("? || ', position ' || ?", [name.clone(), position]),
            )
            .case(row.clone().is_null(), name.clone())
            .case(
                Func::coalesce([columns, Expr::val(1)]).gt(1),
                Expr::cust_with_exprs(
                    "? || ', column ' || ? || ', row ' || ?",
                    [name.clone(), column, row.clone()],
                ),
            )
            .finally(Expr::cust_with_exprs("? || ', row ' || ?", [name, row]))
            .into(),
    }
}

/// The spool's current spot, selecting a spool `s` and its place `p`.
pub(crate) fn current_spot_text(engine: Engine) -> Expr {
    spot_text(
        engine,
        [
            ("p", "name"),
            ("p", "column_count"),
            ("p", "row_count"),
            ("s", "spot_column"),
            ("s", "spot_row"),
            ("s", "position"),
        ]
        .map(Expr::col),
    )
}

/// The spool's home spot, selecting a spool `s` and its home place `h`.
pub(crate) fn home_spot_text(engine: Engine) -> Expr {
    spot_text(
        engine,
        [
            Expr::col(("h", "name")),
            Expr::col(("h", "column_count")),
            Expr::col(("h", "row_count")),
            Expr::col(("s", "home_column")),
            Expr::col(("s", "home_row")),
            Expr::null(),
        ],
    )
}

/// Read a purchase price at the declared `numeric(12, 2)` scale, preserving SQL NULL.
pub(crate) fn price_text(engine: Engine, price: Expr) -> Expr {
    match engine {
        Engine::Postgres => price.cast_as("text"),
        Engine::Sqlite => Expr::case(
            price.clone().is_not_null(),
            Func::cust("printf").args([Expr::val("%.2f"), price]),
        )
        .finally(Expr::null())
        .into(),
    }
}

/// Extract JSON as SQL text. Each path component names an object field, even if it contains dots.
pub(crate) fn json_text(engine: Engine, json: Expr, path: &[&'static str]) -> Expr {
    match engine {
        Engine::Postgres => Func::cust("jsonb_extract_path_text")
            .args(std::iter::once(json).chain(path.iter().copied().map(Expr::val)))
            .into(),
        Engine::Sqlite => {
            // Quotes keep literal dots in field names. The JSON form of booleans is "true"
            // or "false", not the SQLite integers returned by ->>.
            let path = path.iter().fold(String::from("$"), |mut path, field| {
                path.push('.');
                path.push_str(&serde_json::Value::from(*field).to_string());
                path
            });
            Expr::case(
                Func::cust("json_type")
                    .args([json.clone(), Expr::val(path.clone())])
                    .is_in(["true", "false"]),
                json.clone().binary(BinOper::Custom("->"), path.clone()),
            )
            .finally(json.binary(BinOper::Custom("->>"), path).cast_as("text"))
            .into()
        }
    }
}

/// Format a nullable native UUID (SQLite stores its bytes), for a text or JSON projection.
pub(crate) fn uuid_text(engine: Engine, id: Expr) -> Expr {
    match engine {
        Engine::Postgres => id.cast_as("text"),
        Engine::Sqlite => Expr::cust_with_expr(
            "(select case length(h) when 32 then lower(substr(h, 1, 8) || '-' || \
              substr(h, 9, 4) || '-' || substr(h, 13, 4) || '-' || \
              substr(h, 17, 4) || '-' || substr(h, 21)) end from (select hex(?) as h))",
            id,
        ),
    }
}

/// Trim spaces as PostgreSQL's default `btrim` does, not other whitespace.
pub(crate) fn trim_spaces(engine: Engine, text: Expr) -> Expr {
    Func::cust(match engine {
        Engine::Postgres => "btrim",
        Engine::Sqlite => "trim",
    })
    .arg(text)
    .into()
}

/// The matching key for a printed tag: only ASCII letters and digits, uppercased.
pub(crate) fn tag_key(engine: Engine, tag: Expr) -> Expr {
    match engine {
        Engine::Postgres => Func::upper(
            Func::cust("regexp_replace")
                .arg(tag)
                .arg("[^0-9A-Za-z]")
                .arg("")
                .arg("g"),
        )
        .into(),
        Engine::Sqlite => Expr::cust_with_expr(
            "(with recursive tag_chars(rest, kept) as ( \
               select ?, '' union all \
               select substr(rest, 2), kept || \
                   case when substr(rest, 1, 1) glob '[0-9A-Za-z]' \
                        then upper(substr(rest, 1, 1)) else '' end \
               from tag_chars where rest <> '' \
             ) select kept from tag_chars where rest = '')",
            tag,
        ),
    }
}

/// The types Filament looks up by list, with their SQLite JSON-to-SQL conversion.
pub(crate) trait ArrayMember: Into<Value> + ValueType + Serialize {
    fn sqlite_value(value: Expr) -> Expr;
}

impl ArrayMember for String {
    fn sqlite_value(value: Expr) -> Expr {
        value
    }
}

impl ArrayMember for Uuid {
    fn sqlite_value(value: Expr) -> Expr {
        Func::cust("unhex").args([value, Expr::val("-")]).into()
    }
}

/// A membership predicate with one bind on either engine, even for all-inventory reads.
pub(crate) fn in_array<T: ArrayMember>(engine: Engine, column: Expr, values: Vec<T>) -> Expr {
    match engine {
        Engine::Postgres => column.eq_any(values),
        Engine::Sqlite => column.in_subquery(
            Query::select()
                .expr(T::sqlite_value(Expr::col(("requested", "value"))))
                .from_function(
                    Func::cust("json_each").arg(serde_json::json!(values)),
                    "requested",
                )
                .take(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use sea_query::Query;
    use serde_json::json;

    use super::*;
    use crate::database::{Pool, query_pool};

    async fn sqlite() -> Pool {
        Pool::Sqlite(
            sqlx::SqlitePool::connect("sqlite::memory:")
                .await
                .expect("in-memory owner"),
        )
    }

    #[tokio::test]
    async fn sqlite_prices_keep_two_decimal_places_and_do_not_invent_missing_prices() {
        let pool = sqlite().await;
        let amount = |value: Option<f64>| price_text(Engine::Sqlite, Expr::val(value));
        let (whole, fractional, missing): (String, String, Option<String>) = query_pool!(
            &pool,
            Query::select()
                .expr(amount(Some(24.0)))
                .expr(amount(Some(0.1)))
                .expr(amount(None)),
            query_as_with,
            fetch_one
        )
        .expect("price amounts");
        assert_eq!(
            (whole.as_str(), fractional.as_str(), missing),
            ("24.00", "0.10", None)
        );
    }

    #[tokio::test]
    async fn sqlite_json_text_distinguishes_a_dotted_edit_key_and_a_nested_copy() {
        let pool = sqlite().await;
        let details = Expr::val(json!({
            "filament.material": "PETG",
            "filament": { "material": "PLA", "alternate": null }
        }));
        let extract = |path: &[&'static str]| json_text(Engine::Sqlite, details.clone(), path);
        let (edit, copy, missing): (String, String, Option<String>) = query_pool!(
            &pool,
            Query::select()
                .expr(extract(&["filament.material"]))
                .expr(extract(&["filament", "material"]))
                .expr(extract(&["filament", "alternate"])),
            query_as_with,
            fetch_one
        )
        .expect("spool material");
        assert_eq!(
            (edit.as_str(), copy.as_str(), missing),
            ("PETG", "PLA", None)
        );
    }

    #[tokio::test]
    async fn sqlite_tag_matching_keeps_only_ascii_letters_and_digits() {
        let pool = sqlite().await;
        let tag: String = query_pool!(
            &pool,
            Query::select().expr(tag_key(Engine::Sqlite, Expr::val(" 0a-čB_:9 "))),
            query_scalar_with,
            fetch_one
        )
        .expect("tag key");
        assert_eq!(tag, "0AB9");
    }

    #[tokio::test]
    async fn sqlite_membership_above_the_bind_limit_keeps_the_native_uuid() {
        let pool = sqlite().await;
        let id = Uuid::from_u128(0x1234_5678_9abc_def0_aabb_ccdd_eeff_0011);
        let mut ids = vec![Uuid::nil(); 32_766];
        ids.push(id);
        let (present, absent, caption): (bool, bool, String) = query_pool!(
            &pool,
            Query::select()
                .expr(in_array(Engine::Sqlite, Expr::val(id), ids))
                .expr(in_array(Engine::Sqlite, Expr::val(id), Vec::<Uuid>::new()))
                .expr(uuid_text(Engine::Sqlite, Expr::val(id))),
            query_as_with,
            fetch_one
        )
        .expect("UUID lookup and caption");
        assert_eq!(
            (present, absent, caption.as_str()),
            (true, false, "12345678-9abc-def0-aabb-ccddeeff0011")
        );
    }
}
