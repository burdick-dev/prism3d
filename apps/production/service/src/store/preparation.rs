use std::num::NonZeroU64;

use prism3d_contracts::host::identity_v1::Caller;
use prism3d_contracts::projects::protected_input_v1::{
    BoundInput, ByteCount, HoldStatus, HoldStatusReader, InputError, InputFormat, InputPreparation,
    InputSelection, Original, Plate, Preparation, ProductionInputGrant, ProductionRecoveryGrant,
    ProjectsHistory, RequestId, RequestState, Sha256Digest, Source,
};
use sea_query::{Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query, SqliteQueryBuilder};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use uuid::Uuid;

use super::{Pool, Store};

const PREPARATIONS: &str = "request_input_preparations";
const INTENT_COLUMNS: [&str; 8] = [
    "request_id",
    "submitter",
    "artifact_id",
    "projects_store",
    "projects_generation",
    "original_id",
    "original_digest",
    "original_size",
];

/// Failure to journal a request preparation or verify its committed owner status.
#[derive(Debug, thiserror::Error)]
pub enum PreparationError {
    #[error("the Production input journal could not be accessed")]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Projects(#[from] InputError),
    #[error("the verified original size does not fit the Production journal")]
    OriginalSize(#[from] std::num::TryFromIntError),
    #[error("preparation was already journaled; use the status reader")]
    AlreadyJournaled,
}

/// What a status read established, not permission to create or release a hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestInputRecovery {
    /// No local intent could supply the exact Projects lookup binding.
    Unjournaled,
    /// The exact intent exists but Projects had no committed hold at the read.
    /// An in-flight operation could still commit it; do not replay it.
    Unconfirmed,
    /// Projects reported a committed state for the exact request hold.
    Committed(RequestState),
}

impl Store {
    /// Prepare only a request hold, before publishing any dependent queue work.
    /// This is an internal entry point. `request` comes from trusted Production
    /// composition, not the caller; no binding or status is disclosed on a duplicate.
    /// The exact binding is durable before the original caller makes one
    /// acquisition call. No caller or write authority is saved.
    ///
    /// # Errors
    /// Once an intent exists, neither an exact nor a changed duplicate calls
    /// Projects. Use `recover_request_input` to check an ambiguous outcome.
    pub async fn prepare_request_input(
        &self,
        projects: &dyn InputPreparation,
        grant: &ProductionInputGrant,
        caller: &Caller,
        request: RequestId,
        selection: InputSelection,
    ) -> Result<RequestState, PreparationError> {
        if self.preparation(request).await?.is_some() {
            return Err(PreparationError::AlreadyJournaled);
        }
        let input = projects.resolve(grant, caller, selection).await?;
        if input.selection != selection {
            return Err(InputError::Conflict.into());
        }
        let preparation = Preparation {
            request,
            input,
            execution: None,
        };
        self.journal(preparation).await?;
        let prepared = projects.prepare(grant, caller, preparation).await?;
        if prepared.execution.is_some() {
            return Err(InputError::Conflict.into());
        }
        Ok(prepared.request)
    }

    /// Read the exact committed Projects status using only the journal and
    /// the recovery grant. Does not change either store or need a human session.
    ///
    /// # Errors
    /// Propagates owner errors rather than reporting unconfirmed status for
    /// a divergent history, outage or binding conflict.
    pub async fn recover_request_input(
        &self,
        projects: &dyn HoldStatusReader,
        grant: &ProductionRecoveryGrant,
        request: RequestId,
    ) -> Result<RequestInputRecovery, PreparationError> {
        let Some(preparation) = self.preparation(request).await? else {
            return Ok(RequestInputRecovery::Unjournaled);
        };
        match projects.status(grant, preparation.request_hold()).await? {
            Some(HoldStatus::Request(state)) => Ok(RequestInputRecovery::Committed(state)),
            None => Ok(RequestInputRecovery::Unconfirmed),
            Some(HoldStatus::Execution(_)) => Err(InputError::Conflict.into()),
        }
    }

    async fn journal(&self, preparation: Preparation) -> Result<(), PreparationError> {
        let IntentRow {
            request_id,
            submitter,
            artifact_id,
            projects_store,
            projects_generation,
            original_id,
            original_digest,
            original_size,
        } = IntentRow::encode(preparation)?;
        let insert = Query::insert()
            .into_table(PREPARATIONS)
            .columns(INTENT_COLUMNS)
            .values([
                Expr::val(request_id),
                Expr::val(submitter),
                Expr::val(artifact_id),
                Expr::val(projects_store),
                Expr::val(projects_generation),
                Expr::val(original_id),
                Expr::val(original_digest.as_slice()),
                Expr::val(original_size),
            ])
            .expect("each preparation intent column has one value")
            .on_conflict(OnConflict::column("request_id").do_nothing().to_owned())
            .take();
        // The single committed insert is the fence, not the earlier lookup.
        // Never hold an owner transaction across the Projects call.
        let inserted = match &self.0 {
            Pool::Postgres(pool) => {
                let (sql, args) = insert.build_sqlx(PostgresQueryBuilder);
                sqlx::query_with(AssertSqlSafe(sql), args)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
            Pool::Sqlite(pool) => {
                let (sql, args) = insert.build_sqlx(SqliteQueryBuilder);
                sqlx::query_with(AssertSqlSafe(sql), args)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
        };
        if inserted == 1 {
            Ok(())
        } else {
            Err(PreparationError::AlreadyJournaled)
        }
    }

    async fn preparation(
        &self,
        request: RequestId,
    ) -> Result<Option<Preparation>, PreparationError> {
        let select = Query::select()
            .columns(INTENT_COLUMNS)
            .from(PREPARATIONS)
            .and_where(Expr::col("request_id").eq(Uuid::from(request)))
            .take();
        let row = match &self.0 {
            Pool::Postgres(pool) => {
                let (sql, args) = select.build_sqlx(PostgresQueryBuilder);
                sqlx::query_as_with::<_, IntentRow, _>(AssertSqlSafe(sql), args)
                    .fetch_optional(pool)
                    .await?
            }
            Pool::Sqlite(pool) => {
                let (sql, args) = select.build_sqlx(SqliteQueryBuilder);
                sqlx::query_as_with::<_, IntentRow, _>(AssertSqlSafe(sql), args)
                    .fetch_optional(pool)
                    .await?
            }
        };
        Ok(row.map(IntentRow::decode).transpose()?)
    }
}

#[derive(sqlx::FromRow)]
struct IntentRow {
    request_id: Uuid,
    submitter: Uuid,
    artifact_id: Uuid,
    projects_store: Uuid,
    projects_generation: Uuid,
    original_id: Uuid,
    original_digest: [u8; 32],
    original_size: i64,
}

impl IntentRow {
    fn encode(preparation: Preparation) -> Result<Self, PreparationError> {
        let input = preparation.input;
        let Source::Artifact(artifact) = input.selection.source else {
            return Err(InputError::UnsupportedInput.into());
        };
        if input.selection.plate != Plate::Loose || input.original.format != InputFormat::Gcode {
            return Err(InputError::UnsupportedInput.into());
        }
        Ok(Self {
            request_id: preparation.request.into(),
            submitter: input.submitter.into(),
            artifact_id: artifact.into(),
            projects_store: input.history.store.into(),
            projects_generation: input.history.generation.into(),
            original_id: input.original.id.into(),
            original_digest: input.original.digest.0,
            original_size: i64::try_from(input.original.size.0.get())?,
        })
    }

    fn decode(self) -> Result<Preparation, InputError> {
        let size = u64::try_from(self.original_size)
            .ok()
            .and_then(NonZeroU64::new)
            .ok_or(InputError::Conflict)?;
        Ok(Preparation {
            request: self.request_id.into(),
            execution: None,
            input: BoundInput {
                submitter: self.submitter.into(),
                selection: InputSelection {
                    source: Source::Artifact(self.artifact_id.into()),
                    plate: Plate::Loose,
                },
                history: ProjectsHistory {
                    store: self.projects_store.into(),
                    generation: self.projects_generation.into(),
                },
                original: Original {
                    id: self.original_id.into(),
                    digest: Sha256Digest(self.original_digest),
                    size: ByteCount(size),
                    format: InputFormat::Gcode,
                },
            },
        })
    }
}
