mod preparation;

use std::time::Duration;

use prism3d_contracts::host::production_access_v1::RecordedSubmitter;
use serde::Serialize;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

pub use preparation::{PreparationError, RequestInputRecovery};

/// A Production-only Postgres store.
#[derive(Clone)]
pub struct Store(PgPool);

/// Failure to open the configured owner database.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("could not connect to the Production database")]
    Connect(#[source] sqlx::Error),
    #[error("could not check the Production database boundary")]
    Inspect(#[source] sqlx::Error),
    #[error("the configured Production database contains other owners' tables")]
    NotDedicated,
    #[error("could not migrate the Production database")]
    Migrate(#[source] sqlx::migrate::MigrateError),
}

impl Store {
    /// Open and migrate the Production database. Never pass a workshop or
    /// Projects database here.
    ///
    /// # Errors
    /// Returns a connection or migration error; never falls back to another owner.
    pub async fn connect(url: &str) -> Result<Self, StartError> {
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_secs(5))
            .connect(url)
            .await
            .map_err(StartError::Connect)?;
        let foreign_tables = sqlx::query_scalar(
            "select exists (
                select from pg_catalog.pg_class c
                join pg_catalog.pg_namespace n on c.relnamespace=n.oid
                where n.nspname not in ('pg_catalog','information_schema')
                  and n.nspname not like 'pg!_%' escape '!'
                  and c.relkind in ('r','p','f','m','v')
                  and not (n.nspname='public' and c.relname in
                    ('_sqlx_migrations','submissions','plate_requests','reservations',
                     'request_input_preparations'))
            )",
        )
        .fetch_one(&pool)
        .await
        .map_err(StartError::Inspect)?;
        if foreign_tables {
            return Err(StartError::NotDedicated);
        }
        sqlx::migrate!()
            .run(&pool)
            .await
            .map_err(StartError::Migrate)?;
        Ok(Self(pool))
    }

    pub(super) async fn page(
        &self,
        after: i64,
    ) -> Result<impl Iterator<Item = (RecordedSubmitter, Entry)> + use<>, sqlx::Error> {
        let rows: Vec<PageRow> = sqlx::query_as(
            "select r.position,r.submission_id,r.id,r.plate_number,r.priority,r.assigned_printer,
                    s.submitter,s.grant_revision,r.copies as requested,
                    j.claimed,j.claimed_printers,j.completed,j.failed,j.cancelled,j.rejected,
                    r.copies-j.completed as remaining,
                    r.copies-j.originals as unclaimed,
                    j.originals-j.completed-j.claimed as needs_replacement
             from plate_requests r
             join submissions s on s.id=r.submission_id
             cross join lateral (
                 select count(*) filter(where replaces is null) as originals,
                        count(*) filter(where outcome is null) as claimed,
                        coalesce(array_agg(printer_id order by printer_id)
                            filter(where outcome is null), '{}') as claimed_printers,
                        count(*) filter(where outcome='failed') as failed,
                        count(*) filter(where outcome='cancelled') as cancelled,
                        count(*) filter(where outcome='rejected') as rejected,
                        count(*) filter(where outcome='accepted') as completed
                 from reservations where request_id=r.id
             ) j
             where r.position > $1 order by r.position limit 50",
        )
        .bind(after)
        .fetch_all(&self.0)
        .await?;
        Ok(rows.into_iter().map(|row| {
            (
                RecordedSubmitter {
                    profile: row.submitter.into(),
                    revision: row.grant_revision.into(),
                },
                row.entry,
            )
        }))
    }
}

#[derive(sqlx::FromRow)]
struct PageRow {
    submitter: Uuid,
    grant_revision: Uuid,
    #[sqlx(flatten)]
    entry: Entry,
}

/// The existing public queue projection. No submitter, input or grant is
/// included, and the identifiers confer no access to Projects.
#[derive(Serialize, sqlx::FromRow)]
pub struct Entry {
    position: i64,
    submission_id: Uuid,
    id: Uuid,
    plate_number: Option<i64>,
    priority: i32,
    assigned_printer: Option<Uuid>,
    #[sqlx(skip)]
    pub(super) access_hold: bool,
    requested: i32,
    claimed: i64,
    claimed_printers: Vec<Uuid>,
    completed: i64,
    failed: i64,
    cancelled: i64,
    rejected: i64,
    remaining: i64,
    unclaimed: i64,
    needs_replacement: i64,
}
