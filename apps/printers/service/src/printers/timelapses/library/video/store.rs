use std::ops::Range;

use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(super) struct Video {
    id: Uuid,
    pub(super) revision: Uuid,
    pub(super) size: i32,
}

impl Video {
    pub(super) async fn find(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Self>> {
        let (sql, args) = Query::select()
            .columns(["id", "revision"])
            .expr_as(size(), "size")
            .from("timelapses")
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("state").eq("ready"))
            .and_where(Expr::col("video").is_not_null())
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(pool)
            .await
    }

    pub(super) async fn chunk(
        &self,
        pool: &PgPool,
        bytes: Range<i32>,
    ) -> sqlx::Result<Option<Vec<u8>>> {
        let (sql, args) = Query::select()
            .expr(Expr::cust_with_exprs(
                "substring($1 from $2 for $3)",
                [
                    Expr::col("video"),
                    Expr::val(bytes.start + 1),
                    Expr::val(bytes.end - bytes.start),
                ],
            ))
            .from("timelapses")
            .and_where(Expr::col("id").eq(self.id))
            .and_where(Expr::col("state").eq("ready"))
            .and_where(Expr::col("revision").eq(self.revision))
            .and_where(size().eq(self.size))
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_optional(pool)
            .await
    }
}

fn size() -> Expr {
    Func::cust("octet_length").arg(Expr::col("video")).into()
}
