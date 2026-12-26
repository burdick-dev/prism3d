use std::ops::Range;

use sea_query::{Expr, ExprTrait, Func, JoinType, Query};
use uuid::Uuid;

use crate::database::{Engine, Pool, Read, query_pool, query_read};

#[derive(sqlx::FromRow)]
pub(in crate::printers::timelapses) struct Video {
    id: Uuid,
    pub(in crate::printers::timelapses) revision: Uuid,
    pub(in crate::printers::timelapses) size: i32,
    pub(super) media_id: Option<Uuid>,
    pub(super) sha256: Option<Vec<u8>>,
}

impl Video {
    pub(in crate::printers::timelapses) async fn find<'a, 't: 'a>(
        db: impl Into<Read<'a, 't>>,
        id: Uuid,
    ) -> sqlx::Result<Option<Self>> {
        let db = db.into();
        let stmt = Query::select()
            .columns(["id", "revision", "media_id", "sha256"])
            .expr_as(
                Func::coalesce([Expr::col("bytes"), size(db.engine())]),
                "size",
            )
            .from("timelapses")
            .join(
                JoinType::LeftJoin,
                "timelapse_media",
                Expr::col("media_id").equals("object_id"),
            )
            .and_where(Expr::col("id").eq(id))
            .and_where(Expr::col("state").eq("ready"))
            .and_where(
                Expr::col("video")
                    .is_not_null()
                    .or(Expr::col("media_id").is_not_null()),
            )
            .take();
        query_read!(db, stmt, query_as_with, fetch_optional)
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
