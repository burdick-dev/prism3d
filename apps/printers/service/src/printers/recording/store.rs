use sqlx::{PgConnection, PgPool};

use super::Policy;

pub(super) async fn read(pool: &PgPool) -> sqlx::Result<Policy> {
    sqlx::query_as("select threshold, revision from print_recording_policy where singleton")
        .fetch_one(pool)
        .await
}

pub(super) async fn save(db: &mut PgConnection, policy: Policy) -> sqlx::Result<Option<Policy>> {
    sqlx::query_as(
        "update print_recording_policy set threshold=$1, revision=gen_random_uuid()
         where singleton and revision=$2 returning threshold, revision",
    )
    .bind(policy.threshold)
    .bind(policy.revision)
    .fetch_optional(db)
    .await
}
