use std::ops::Range;

use sqlx::PgPool;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(super) struct Video {
    id: Uuid,
    pub(super) revision: Uuid,
    pub(super) size: i32,
}

impl Video {
    pub(super) async fn find(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Self>> {
        sqlx::query_as(
            "select id, revision, octet_length(video) as size from timelapses
             where id = $1 and state = 'ready' and video is not null",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
    }

    pub(super) async fn chunk(
        &self,
        pool: &PgPool,
        bytes: Range<i32>,
    ) -> sqlx::Result<Option<Vec<u8>>> {
        sqlx::query_scalar(
            "select substring(video from $2 for $3) from timelapses
             where id = $1 and state = 'ready' and revision = $4 and octet_length(video) = $5",
        )
        .bind(self.id)
        .bind(bytes.start + 1)
        .bind(bytes.end - bytes.start)
        .bind(self.revision)
        .bind(self.size)
        .fetch_optional(pool)
        .await
    }
}
