use prism3d_identity::bootstrap::nominate;
use prism3d_identity::profiles::{Admission, Arrival, admit};
use sqlx::PgPool;
use uuid::Uuid;

use super::support::database;

const NOMINEE: Uuid = Uuid::from_u128(2);
const OTHER: Uuid = Uuid::from_u128(1);
const ISSUER: &str = "https://issuer.invalid";
const SUBJECT: &str = "fixture-nominee";

#[tokio::test]
async fn an_existing_sign_in_cannot_confirm_a_nomination_after_the_roster_changes() {
    let database = database().await;
    let pool = &database.pool;
    prepare_nomination(pool).await;
    sqlx::query("insert into profiles (id, name) values ($1, 'New member')")
        .bind(OTHER)
        .execute(pool)
        .await
        .unwrap();

    sign_in(pool).await;
    assert_eq!(grant(pool).await, ("member".into(), 0));

    nominate(pool, NOMINEE).await.unwrap();
    sign_in(pool).await;
    assert_eq!(grant(pool).await, ("admin".into(), 1));
}

async fn prepare_nomination(pool: &PgPool) {
    sqlx::query("insert into profiles (id, name) values ($1, 'Nominee')")
        .bind(NOMINEE)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "insert into profile_sign_ins (issuer, subject, profile_id, provider_name)
         values ($1, $2, $3, 'Fixture issuer')",
    )
    .bind(ISSUER)
    .bind(SUBJECT)
    .bind(NOMINEE)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("insert into workshop_admin_bootstrap (roster) values ('{}')")
        .execute(pool)
        .await
        .unwrap();
    nominate(pool, NOMINEE).await.unwrap();
}

async fn sign_in(pool: &PgPool) {
    let admitted = admit(
        pool,
        &Arrival {
            issuer: ISSUER,
            subject: SUBJECT,
            provider_name: "Fixture issuer",
            code: None,
            name: "",
        },
    )
    .await
    .unwrap();
    assert_eq!(admitted, Admission::Linked(NOMINEE));
}

async fn grant(pool: &PgPool) -> (String, i64) {
    sqlx::query_as("select workshop_role, access_version from profiles where id = $1")
        .bind(NOMINEE)
        .fetch_one(pool)
        .await
        .unwrap()
}
