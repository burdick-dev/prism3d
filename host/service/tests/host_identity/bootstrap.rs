use prism3d_host::HostPool;
use prism3d_identity::bootstrap::nominate;
use prism3d_identity::profiles::{Admission, Arrival, admit};
use uuid::Uuid;

use super::support::{database, fixture_query};

const NOMINEE: Uuid = Uuid::from_u128(2);
const OTHER: Uuid = Uuid::from_u128(1);
const ISSUER: &str = "https://issuer.invalid";
const SUBJECT: &str = "fixture-nominee";

#[tokio::test]
async fn an_existing_sign_in_cannot_confirm_a_nomination_after_the_roster_changes() {
    let database = database().await;
    let pool = &database.pool;
    prepare_nomination(pool).await;
    fixture_query!(
        execute,
        pool,
        "insert into profiles (id, name) values ($1, 'New member')",
        OTHER
    )
    .unwrap();

    sign_in(pool).await;
    assert_eq!(grant(pool).await, ("member".into(), 0));

    nominate(pool, NOMINEE).await.unwrap();
    sign_in(pool).await;
    assert_eq!(grant(pool).await, ("admin".into(), 1));
}

async fn prepare_nomination(pool: &HostPool) {
    fixture_query!(
        execute,
        pool,
        "insert into profiles (id, name) values ($1, 'Nominee')",
        NOMINEE
    )
    .unwrap();
    fixture_query!(
        execute,
        pool,
        "insert into profile_sign_ins (issuer, subject, profile_id, provider_name, link_id)
         values ($1, $2, $3, 'Fixture issuer', $4)",
        ISSUER,
        SUBJECT,
        NOMINEE,
        Uuid::new_v4(),
    )
    .unwrap();
    match pool {
        HostPool::Postgres(pool) => {
            sqlx::query("insert into workshop_admin_bootstrap (roster) values ('{}')")
                .execute(pool)
                .await
                .map(drop)
        }
        HostPool::Sqlite(pool) => {
            sqlx::query("insert into workshop_admin_bootstrap (roster) values ('[]')")
                .execute(pool)
                .await
                .map(drop)
        }
    }
    .unwrap();
    nominate(pool, NOMINEE).await.unwrap();
}

async fn sign_in(pool: &HostPool) {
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

async fn grant(pool: &HostPool) -> (String, i64) {
    fixture_query!(
        pool,
        query_as,
        fetch_one,
        "select workshop_role, access_version from profiles where id = $1",
        NOMINEE,
    )
    .unwrap()
}
