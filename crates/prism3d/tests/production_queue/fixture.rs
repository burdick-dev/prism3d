use prism3d_contracts::host::production_access_v1::RecordedSubmitter;
use production_service::Store;
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use uuid::Uuid;

pub(super) enum Database {
    Postgres(test_support::Postgres),
    Sqlite(tempfile::TempDir, SqlitePool),
}

macro_rules! owner {
    ($db:expr, $pool:ident, $operation:expr) => {
        match $db {
            $crate::fixture::Database::Postgres(postgres) => {
                let $pool = &postgres.pool;
                $operation
            }
            $crate::fixture::Database::Sqlite(_, $pool) => $operation,
        }
    };
}
pub(super) use owner;

impl Database {
    pub(super) async fn sqlite() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let options = SqliteConnectOptions::new()
            .filename(directory.path().join("production.sqlite3"))
            .create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        Self::Sqlite(directory, pool)
    }

    pub(super) async fn open(&self) -> Store {
        match self {
            Self::Postgres(db) => Store::connect(&db.url).await.unwrap(),
            Self::Sqlite(directory, _) => {
                Store::connect_sqlite(&directory.path().join("production.sqlite3"))
                    .await
                    .unwrap()
            }
        }
    }

    pub(super) async fn seed(&self, author: RecordedSubmitter) -> (Uuid, Uuid) {
        let submission = owner!(
            self,
            pool,
            sqlx::query_scalar::<_, Uuid>(
                "insert into submissions (submitter,grant_revision,submission_key)
             values ($1,$2,$3) returning id"
            )
            .bind(Uuid::from(author.profile))
            .bind(Uuid::from(author.revision))
            .bind(Uuid::from_u128(1))
            .fetch_one(pool)
            .await
            .unwrap()
        );
        let request = Uuid::from_u128(100);
        owner!(
            self,
            pool,
            sqlx::query(
                "insert into plate_requests (id,submission_id,project_id,revision_id,plate_number,
                                         copies,requirements,priority,assigned_printer)
             values ($1,$2,$3,$4,4294967295,8,'{\"format\":\"sliced_3mf\"}',-2,$5)"
            )
            .bind(request)
            .bind(submission)
            .bind(Uuid::from_u128(3))
            .bind(Uuid::from_u128(4))
            .bind(Uuid::from_u128(21))
            .execute(pool)
            .await
            .unwrap()
            .rows_affected()
        );
        for number in 101..=150 {
            owner!(
                self,
                pool,
                sqlx::query(
                    "insert into plate_requests (id,submission_id,artifact_id,copies,requirements)
                 values ($1,$2,$3,5,'{\"format\":\"gcode\"}')"
                )
                .bind(Uuid::from_u128(number))
                .bind(submission)
                .bind(Uuid::from_u128(2))
                .execute(pool)
                .await
                .unwrap()
                .rows_affected()
            );
        }
        self.seed_reservations(request).await;
        (submission, request)
    }

    async fn seed_reservations(&self, request: Uuid) {
        owner!(self, pool, sqlx::query(
            "insert into reservations (id,request_id,printer_id,outcome,decided_at,rejection_reason)
             values ($2,$1,$3,'accepted','2026-01-01T00:00:00.000000Z',null),
                    ($4,$1,$5,'failed','2026-01-01T00:00:00.000000Z',null),
                    ($6,$1,$7,'failed','2026-01-01T00:00:00.000000Z',null),
                    ($8,$1,$9,'cancelled','2026-01-01T00:00:00.000000Z',null),
                    ($10,$1,$11,'rejected','2026-01-01T00:00:00.000000Z','fixture')")
            .bind(request)
            .bind(Uuid::from_u128(11)).bind(Uuid::from_u128(31))
            .bind(Uuid::from_u128(12)).bind(Uuid::from_u128(32))
            .bind(Uuid::from_u128(13)).bind(Uuid::from_u128(33))
            .bind(Uuid::from_u128(14)).bind(Uuid::from_u128(34))
            .bind(Uuid::from_u128(15)).bind(Uuid::from_u128(35))
            .execute(pool).await.unwrap().rows_affected());
        owner!(
            self,
            pool,
            sqlx::query(
                "insert into reservations (id,request_id,printer_id,replaces)
             values ($1,$2,$3,null), ($4,$2,$5,$6)"
            )
            .bind(Uuid::from_u128(16))
            .bind(request)
            .bind(Uuid::from_u128(22))
            .bind(Uuid::from_u128(17))
            .bind(Uuid::from_u128(21))
            .bind(Uuid::from_u128(12))
            .execute(pool)
            .await
            .unwrap()
            .rows_affected()
        );
    }
}
