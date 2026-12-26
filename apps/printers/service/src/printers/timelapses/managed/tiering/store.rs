use std::time::UNIX_EPOCH;

use prism3d_contracts::storage::objects_v1::{Content, ObjectRef, VERSION};
use sea_query::{Expr, ExprTrait, Order, Query, UpdateStatement};

use super::{
    CLIPS, Duration, PolicyAssignment, PolicyVersion, Pool, StorageError, SystemTime, TierOutcome,
    TransferRequest, Uuid,
};
use crate::database::query_pool;

const MEDIA: &str = "timelapse_media";
const SWITCHED: &str = "switched";

pub(in crate::printers::timelapses::managed) fn journal(
    update: &mut UpdateStatement,
    assignment: PolicyAssignment,
) -> sqlx::Result<()> {
    let age_origin = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| sqlx::Error::Encode(e.into()))?;
    let nanos = i64::try_from(age_origin.as_nanos()).map_err(|e| sqlx::Error::Encode(e.into()))?;
    update
        .value("tier_id", Uuid::new_v4())
        .value("tier_policy", assignment.policy.id)
        .value("tier_revision", assignment.policy.revision)
        .value("tier_assignment", assignment.revision)
        .value("finalized_ns", nanos)
        .value("tier_status", "queued");
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Intent {
    tier_id: Uuid,
    tier_policy: Uuid,
    tier_revision: Uuid,
    tier_assignment: Uuid,
    finalized_ns: i64,
    object_id: Uuid,
    bytes: i32,
    sha256: Vec<u8>,
}

impl Intent {
    fn request(self) -> Result<TransferRequest, StorageError> {
        let nanos =
            u64::try_from(self.finalized_ns).map_err(|_negative| StorageError::Uncertain)?;
        Ok(TransferRequest {
            id: self.tier_id.into(),
            assignment: PolicyAssignment {
                subject: CLIPS,
                revision: self.tier_assignment,
                policy: PolicyVersion {
                    id: self.tier_policy,
                    revision: self.tier_revision,
                },
            },
            reference: ObjectRef {
                object: self.object_id.into(),
                content: Content {
                    bytes: u64::try_from(self.bytes)
                        .map_err(|_negative| StorageError::Uncertain)?,
                    sha256: self
                        .sha256
                        .try_into()
                        .map_err(|_length| StorageError::Uncertain)?,
                },
            },
            finalized_at: UNIX_EPOCH + Duration::from_nanos(nanos),
        })
    }
}

fn history(lineage: Uuid) -> Expr {
    Expr::exists(
        Query::select()
            .column("singleton")
            .from("timelapse_storage")
            .and_where(Expr::col("lineage").eq(lineage))
            .and_where(Expr::col("contract_version").eq(i32::from(VERSION)))
            .take(),
    )
}

fn live(lineage: Uuid) -> Expr {
    let linked = Query::select()
        .column("id")
        .from("timelapses")
        .and_where(Expr::col("media_id").equals((MEDIA, "object_id")))
        .and_where(Expr::col("state").eq("ready"))
        .take();
    history(lineage)
        .and(Expr::col("retirement").eq(0_i16))
        .and(Expr::col("tier_id").is_not_null())
        .and(Expr::col("tier_status").ne(SWITCHED))
        .and(Expr::exists(linked))
}

fn exact(request: TransferRequest) -> Result<Expr, StorageError> {
    let age_origin = request
        .finalized_at
        .duration_since(UNIX_EPOCH)
        .map_err(|_before_epoch| StorageError::Conflict)?;
    let nanos = i64::try_from(age_origin.as_nanos()).map_err(|_overflow| StorageError::Conflict)?;
    let bytes = i32::try_from(request.reference.content.bytes)
        .map_err(|_overflow| StorageError::Conflict)?;
    Ok(Expr::col("tier_id")
        .eq(Uuid::from(request.id))
        .and(Expr::val(request.assignment.subject == CLIPS))
        .and(Expr::col("tier_assignment").eq(request.assignment.revision))
        .and(Expr::col("tier_policy").eq(request.assignment.policy.id))
        .and(Expr::col("tier_revision").eq(request.assignment.policy.revision))
        .and(Expr::col("finalized_ns").eq(nanos))
        .and(Expr::col("object_id").eq(Uuid::from(request.reference.object)))
        .and(Expr::col("bytes").eq(bytes))
        .and(Expr::col("sha256").eq(request.reference.content.sha256.to_vec())))
}

fn uncertain(error: sqlx::Error) -> StorageError {
    tracing::warn!(%error, "cannot confirm clip tiering journal");
    StorageError::Uncertain
}

pub(super) async fn next(
    pool: &Pool,
    lineage: Uuid,
    cursor: Option<Uuid>,
) -> Result<Option<TransferRequest>, StorageError> {
    let mut query = Query::select();
    query
        .columns([
            "tier_id",
            "tier_policy",
            "tier_revision",
            "tier_assignment",
            "finalized_ns",
            "object_id",
            "bytes",
            "sha256",
        ])
        .from(MEDIA)
        .and_where(live(lineage))
        .order_by("tier_id", Order::Asc)
        .limit(1);
    if let Some(after) = cursor {
        query.and_where(Expr::col("tier_id").gt(after));
    }
    let found: Option<Intent> =
        query_pool!(pool, query, query_as_with, fetch_optional).map_err(uncertain)?;
    found.map(Intent::request).transpose()
}

pub(super) async fn eligible(
    pool: &Pool,
    lineage: Uuid,
    request: TransferRequest,
) -> Result<bool, StorageError> {
    let query = Query::select()
        .column("write_id")
        .from(MEDIA)
        .and_where(live(lineage))
        .and_where(exact(request)?)
        .take();
    let found: Option<Uuid> =
        query_pool!(pool, query, query_scalar_with, fetch_optional).map_err(uncertain)?;
    Ok(found.is_some())
}

pub(super) async fn record(
    pool: &Pool,
    lineage: Uuid,
    request: TransferRequest,
    outcome: TierOutcome,
) -> Result<(), StorageError> {
    let status = match outcome {
        TierOutcome::Stay => "waiting".to_owned(),
        TierOutcome::Switched => SWITCHED.to_owned(),
        TierOutcome::Blocked { step, reason } => format!("blocked:{step:?}:{reason:?}"),
    };
    let update = Query::update()
        .table(MEDIA)
        .value("tier_status", status)
        .and_where(history(lineage))
        .and_where(exact(request)?)
        .and_where(Expr::col("tier_status").ne(SWITCHED))
        .take();
    if query_pool!(pool, update, query_with, execute)
        .map_err(uncertain)?
        .rows_affected()
        != 1
    {
        return Err(StorageError::Uncertain);
    }
    Ok(())
}
