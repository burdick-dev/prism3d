mod expressions;
mod order;

use sea_query::{Cond, Condition, Expr, ExprTrait, Func, LockType, OnConflict, Order, Query};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use uuid::Uuid;

use super::input::{Change, Create, Details, Page, Target, Update};
use super::{ApiError, CONFLICT, MISSING};
use crate::database::expressions::uuid;
use crate::database::{Pool, Transaction, query_tx};

const QUEUES: &str = "project_design_queues";
const DESIGNS: &str = "project_designs";
const RECEIPTS: &str = "project_design_receipts";
const LIST: &str = "project_design_list";

#[derive(Serialize)]
pub(super) struct Queue {
    scope: Uuid,
    revision: Uuid,
    items: Vec<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<Uuid>,
}

#[derive(Serialize)]
struct Item {
    id: Uuid,
    status: String,
    details: Json<Details>,
    target: Option<Value>,
}

#[derive(sqlx::FromRow)]
struct ItemRow {
    id: Uuid,
    status: String,
    details: Json<Details>,
    available: bool,
    project_id: Option<Uuid>,
    model_id: Option<Uuid>,
    revision_id: Option<Uuid>,
    snapshot_id: Option<Uuid>,
}

impl From<ItemRow> for Item {
    fn from(row: ItemRow) -> Self {
        let target = row.target();
        Item {
            id: row.id,
            status: row.status,
            details: row.details,
            target,
        }
    }
}

impl ItemRow {
    fn target(&self) -> Option<Value> {
        if !self.available {
            return Some(serde_json::json!({"unavailable": true}));
        }
        let ids = [
            ("project_id", Some(self.project_id?)),
            ("model_id", self.model_id),
            ("revision_id", self.revision_id),
            ("snapshot_id", self.snapshot_id),
        ];
        Some(Value::Object(
            ids.into_iter()
                .filter_map(|(name, id)| Some((name.into(), Value::String(id?.to_string()))))
                .collect(),
        ))
    }
}

const PAGE_SIZE: usize = 100;

fn design(owner: Uuid, id: Uuid) -> Condition {
    Cond::all()
        .add(Expr::col("profile_id").eq(owner))
        .add(Expr::col("id").eq(id))
}

fn encode_details(details: Details) -> Result<Value, sqlx::Error> {
    serde_json::to_value(details).map_err(|error| sqlx::Error::Encode(Box::new(error)))
}

pub(super) async fn list(pool: &Pool, owner: Uuid, page: Page) -> Result<Queue, ApiError> {
    let mut tx = pool.begin().await?;
    // Writers take the queue row first. Read its version and items together,
    // without manufacturing a queue just because someone opened Workspace.
    let queue = Query::select()
        .column("revision")
        .from(QUEUES)
        .and_where(Expr::col("profile_id").eq(owner))
        .lock(LockType::Share)
        .take();
    let revision = query_tx!(&mut tx, queue, query_scalar_with, fetch_optional)?;
    let position = match (page.after, page.revision) {
        (None, None) => 0_i64,
        (Some(id), Some(expected)) if revision == Some(expected) => {
            let cursor = Query::select()
                .column("position")
                .from(DESIGNS)
                .cond_where(design(owner, id))
                .take();
            query_tx!(&mut tx, cursor, query_scalar_with, fetch_optional)?.ok_or(CONFLICT)?
        }
        _ => return Err(CONFLICT),
    };
    let Some(revision) = revision else {
        return Ok(Queue {
            scope: owner,
            revision: Uuid::nil(),
            items: vec![],
            next: None,
        });
    };
    let page = Query::select()
        .columns([
            "id",
            "status",
            "details",
            "available",
            "project_id",
            "model_id",
            "revision_id",
            "snapshot_id",
        ])
        .from(LIST)
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("position").gt(position))
        .order_by("position", Order::Asc)
        // One row past the page shows whether another page follows.
        .limit(PAGE_SIZE as u64 + 1)
        .take();
    let mut rows: Vec<ItemRow> = query_tx!(&mut tx, page, query_as_with, fetch_all)?;
    tx.commit().await?;
    let next = (rows.len() > PAGE_SIZE).then(|| rows[PAGE_SIZE - 1].id);
    rows.truncate(PAGE_SIZE);
    Ok(Queue {
        scope: owner,
        revision,
        items: rows.into_iter().map(Item::from).collect(),
        next,
    })
}

pub(super) async fn create(
    pool: &Pool,
    owner: Uuid,
    request: Create,
) -> Result<(Uuid, bool), ApiError> {
    let bytes = serde_json::to_vec(&request).or(Err(ApiError::invalid("Invalid design.")))?;
    let fingerprint = Sha256::digest(bytes);
    let mut tx = pool.begin().await?;
    let queue = Query::insert()
        .into_table(QUEUES)
        .columns(["profile_id"])
        .values([Expr::val(owner)])
        .expect("the profile fills the only insert column")
        .on_conflict(
            OnConflict::column("profile_id")
                .value("revision", uuid(tx.engine()))
                .to_owned(),
        )
        .take();
    query_tx!(&mut tx, queue, query_with, execute)?;
    let existing = Query::select()
        .column((DESIGNS, "id"))
        .expr(Expr::col((RECEIPTS, "fingerprint")).eq(fingerprint.as_slice()))
        .from(RECEIPTS)
        .left_join(
            DESIGNS,
            Expr::col((DESIGNS, "profile_id"))
                .equals((RECEIPTS, "profile_id"))
                .and(Expr::col((DESIGNS, "id")).equals((RECEIPTS, "id"))),
        )
        .and_where(Expr::col((RECEIPTS, "profile_id")).eq(owner))
        .and_where(Expr::col((RECEIPTS, "request_id")).eq(request.request_id))
        .take();
    let receipt: Option<(Option<Uuid>, bool)> =
        query_tx!(&mut tx, existing, query_as_with, fetch_optional)?;
    if let Some(result) = receipt {
        // A replay, including one after an edit, must not advance the list revision.
        tx.rollback().await?;
        return match result {
            (Some(id), true) => Ok((id, false)),
            _ => Err(CONFLICT),
        };
    }
    let id = insert_design(&mut tx, owner, request, fingerprint.as_slice()).await?;
    tx.commit().await?;
    Ok((id, true))
}

async fn insert_design(
    tx: &mut Transaction<'_>,
    owner: Uuid,
    request: Create,
    fingerprint: &[u8],
) -> Result<Uuid, ApiError> {
    let receipt = Query::insert()
        .into_table(RECEIPTS)
        .columns(["profile_id", "request_id", "fingerprint"])
        .values([
            Expr::val(owner),
            Expr::val(request.request_id),
            Expr::val(fingerprint),
        ])
        .expect("the profile, request and fingerprint fill all insert columns")
        .returning_col("id")
        .take();
    let id: Uuid = query_tx!(tx, receipt, query_scalar_with, fetch_one)?;
    let next_design = Query::select()
        .exprs([
            Expr::val(owner),
            Expr::val(id),
            Func::coalesce([Func::max(Expr::col("position")).into(), Expr::val(0_i64)]).add(1),
            Expr::val(encode_details(request.details)?),
        ])
        .from(DESIGNS)
        .and_where(Expr::col("profile_id").eq(owner))
        .take();
    let insert = Query::insert()
        .into_table(DESIGNS)
        .columns(["profile_id", "id", "position", "details"])
        .select_from(next_design)
        .expect("the next design fills all insert columns")
        .take();
    query_tx!(tx, insert, query_with, execute)?;
    if request.target.is_some() {
        link(tx, owner, id, request.target).await?;
    }
    Ok(id)
}

pub(super) async fn update(pool: &Pool, owner: Uuid, request: Update) -> Result<Uuid, ApiError> {
    let mut tx = pool.begin().await?;
    let queue = Query::update()
        .table(QUEUES)
        .value("revision", uuid(tx.engine()))
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("revision").eq(request.revision))
        .returning_col("revision")
        .take();
    let revision = query_tx!(&mut tx, queue, query_scalar_with, fetch_optional)?.ok_or(CONFLICT)?;
    match request.change {
        Change::Edit { id, details } => edit(&mut tx, owner, id, details).await?,
        Change::Link { id, target } => link(&mut tx, owner, id, target).await?,
        Change::Move { id, before } => order::move_before(&mut tx, owner, id, before).await?,
        Change::SetAside { id } => transition(&mut tx, owner, id, "active", "set_aside").await?,
        Change::Resume { id } => transition(&mut tx, owner, id, "set_aside", "active").await?,
        Change::Complete { id } => transition(&mut tx, owner, id, "active", "completed").await?,
        Change::Reopen { id } => transition(&mut tx, owner, id, "completed", "active").await?,
        Change::Remove { id } => {
            let delete = Query::delete()
                .from_table(DESIGNS)
                .cond_where(design(owner, id))
                .returning_col("id")
                .take();
            query_tx!(&mut tx, delete, query_with, fetch_optional)?.ok_or(MISSING)?;
        }
    }
    tx.commit().await?;
    Ok(revision)
}

async fn edit(
    tx: &mut Transaction<'_>,
    owner: Uuid,
    id: Uuid,
    changes: Map<String, Value>,
) -> Result<(), ApiError> {
    let read = Query::select()
        .column("details")
        .from(DESIGNS)
        .cond_where(design(owner, id))
        .take();
    let Json(current) = query_tx!(tx, read, query_scalar_with, fetch_optional)?.ok_or(MISSING)?;
    let details = Details::edited(current, changes)?;
    let update = Query::update()
        .table(DESIGNS)
        .value("details", encode_details(details)?)
        .cond_where(design(owner, id))
        .take();
    query_tx!(tx, update, query_with, execute)?;
    Ok(())
}

async fn link(
    tx: &mut Transaction<'_>,
    owner: Uuid,
    id: Uuid,
    target: Option<Target>,
) -> Result<(), ApiError> {
    let target = target.as_ref();
    if let Some(link) = target {
        link.validate()?;
    }
    let update = Query::update()
        .table(DESIGNS)
        .value("project_id", target.map(|t| t.project_id))
        .value("model_id", target.and_then(|t| t.model_id))
        .value("revision_id", target.and_then(|t| t.revision_id))
        .value("snapshot_id", target.and_then(|t| t.snapshot_id))
        .cond_where(design(owner, id))
        .take();
    query_tx!(tx, update, query_with, execute)?;
    require_available(tx, owner, id).await
}

// Serialize the action with membership removal. Reading the view alone could
// see the previous membership while a revocation is waiting to commit.
async fn require_available(
    tx: &mut Transaction<'_>,
    owner: Uuid,
    id: Uuid,
) -> Result<(), ApiError> {
    let membership = Query::select()
        .expr(Expr::val(1))
        .from("project_members")
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("project_id").equals((LIST, "project_id")))
        .lock(LockType::Share)
        .take();
    let available = Query::select()
        .expr(Expr::val(1))
        .from(LIST)
        .cond_where(design(owner, id))
        .and_where(Expr::col("available"))
        .and_where(
            Expr::col("project_id")
                .is_null()
                .or(Expr::exists(membership)),
        )
        .take();
    query_tx!(tx, available, query_with, fetch_optional)?.ok_or(MISSING)?;
    Ok(())
}

async fn transition(
    tx: &mut Transaction<'_>,
    owner: Uuid,
    id: Uuid,
    from: &str,
    to: &str,
) -> Result<(), ApiError> {
    let read = Query::select()
        .column("status")
        .from(DESIGNS)
        .cond_where(design(owner, id))
        .take();
    let status: String = query_tx!(tx, read, query_scalar_with, fetch_optional)?.ok_or(MISSING)?;
    if status != from {
        return Err(CONFLICT);
    }
    if to == "active" {
        require_available(tx, owner, id).await?;
    }
    let update = Query::update()
        .table(DESIGNS)
        .value("status", to)
        .cond_where(design(owner, id))
        .take();
    query_tx!(tx, update, query_with, execute)?;
    Ok(())
}
