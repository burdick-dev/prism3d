use std::ops::Range;

use sea_query::{Expr, ExprTrait, Func, Query};
use uuid::Uuid;

use crate::database::{Engine, Pool, query_pool};

#[derive(sqlx::FromRow)]
pub(super) struct Video {
    id: Uuid,
    pub(super) revision: Uuid,
    pub(super) size: i32,
}

impl Video {
    pub(super) async fn find(pool: &Pool, id: Uuid) -> sqlx::Result<Option<Self>> {
        let stmt = Query::select()
            .columns(["id", "revision"])
            .expr_as(size(pool.engine()), "size")
            .from("timelapses")
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("state").eq("ready"))
            .and_where(Expr::col("video").is_not_null())
            .take();
        query_pool!(pool, stmt, query_as_with, fetch_optional)
    }

    pub(super) async fn chunk(
        &self,
        pool: &Pool,
        bytes: Range<i32>,
    ) -> sqlx::Result<Option<Vec<u8>>> {
        let engine = pool.engine();
        let args = [
            Expr::col("video"),
            Expr::val(bytes.start + 1),
            Expr::val(bytes.end - bytes.start),
        ];
        let slice = match engine {
            Engine::Postgres => Expr::cust_with_exprs("substring($1 from $2 for $3)", args),
            Engine::Sqlite => Func::cust("substr").args(args).into(),
        };
        let stmt = Query::select()
            .expr(slice)
            .from("timelapses")
            .and_where(Expr::col("id").eq(self.id))
            .and_where(Expr::col("state").eq("ready"))
            .and_where(Expr::col("revision").eq(self.revision))
            .and_where(size(engine).eq(self.size))
            .take();
        query_pool!(pool, stmt, query_scalar_with, fetch_optional)
    }
}

fn size(engine: Engine) -> Expr {
    Func::cust(match engine {
        Engine::Postgres => "octet_length",
        Engine::Sqlite => "length",
    })
    .arg(Expr::col("video"))
    .into()
}
