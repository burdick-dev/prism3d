use sea_query::{
    CommonTableExpression, Cond, Condition, Expr, ExprTrait, Func, LockType, OnConflict, Order,
    PostgresQueryBuilder, Query, WithClause,
};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgPool, PgTransaction};
use uuid::Uuid;

use super::input::{Change, Create, Details, Page, Target, Update};
use super::{ApiError, CONFLICT, MISSING};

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

#[derive(Serialize, sqlx::FromRow)]
struct Item {
    id: Uuid,
    status: String,
    details: Json<Details>,
    target: Option<Value>,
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

pub(super) async fn list(pool: &PgPool, owner: Uuid, page: Page) -> Result<Queue, ApiError> {
    let mut tx = pool.begin().await?;
    // Writers take the queue row first. Read its version and items together,
    // without manufacturing a queue just because someone opened Workspace.
    let (sql, args) = Query::select()
        .column("revision")
        .from(QUEUES)
        .and_where(Expr::col("profile_id").eq(owner))
        .lock(LockType::Share)
        .build_sqlx(PostgresQueryBuilder);
    let revision = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    let position = match (page.after, page.revision) {
        (None, None) => 0_i64,
        (Some(id), Some(expected)) if revision == Some(expected) => {
            let (sql, args) = Query::select()
                .column("position")
                .from(DESIGNS)
                .cond_where(design(owner, id))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_scalar_with(AssertSqlSafe(sql), args)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(CONFLICT)?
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
    let target = Expr::case(
        Expr::col("available").not(),
        serde_json::json!({"unavailable": true}),
    )
    .case(
        Expr::col("project_id").is_not_null(),
        Expr::cust(
            "jsonb_strip_nulls(jsonb_build_object(
                'project_id', project_id, 'model_id', model_id,
                'revision_id', revision_id, 'snapshot_id', snapshot_id))",
        ),
    );
    let (sql, args) = Query::select()
        .columns(["id", "status", "details"])
        .expr_as(target, "target")
        .from(LIST)
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("position").gt(position))
        .order_by("position", Order::Asc)
        // One row past the page shows whether another page follows.
        .limit(PAGE_SIZE as u64 + 1)
        .build_sqlx(PostgresQueryBuilder);
    let mut items: Vec<Item> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    let next = (items.len() > PAGE_SIZE).then(|| items[PAGE_SIZE - 1].id);
    items.truncate(PAGE_SIZE);
    Ok(Queue {
        scope: owner,
        revision,
        items,
        next,
    })
}

pub(super) async fn create(
    pool: &PgPool,
    owner: Uuid,
    request: Create,
) -> Result<(Uuid, bool), ApiError> {
    let bytes = serde_json::to_vec(&request).or(Err(ApiError::invalid("Invalid design.")))?;
    let fingerprint = Sha256::digest(bytes);
    let mut tx = pool.begin().await?;
    let (sql, args) = Query::insert()
        .into_table(QUEUES)
        .columns(["profile_id"])
        .values([Expr::val(owner)])
        .expect("the profile fills the only insert column")
        .on_conflict(
            OnConflict::column("profile_id")
                .value("revision", Func::cust("gen_random_uuid"))
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let (sql, args) = Query::select()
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
        .build_sqlx(PostgresQueryBuilder);
    let receipt: Option<(Option<Uuid>, bool)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?;
    if let Some(result) = receipt {
        // A replay, including one after an edit, must not advance the list revision.
        tx.rollback().await?;
        return match result {
            (Some(id), true) => Ok((id, false)),
            _ => Err(CONFLICT),
        };
    }
    let (sql, args) = Query::insert()
        .into_table(RECEIPTS)
        .columns(["profile_id", "request_id", "fingerprint"])
        .values([
            Expr::val(owner),
            Expr::val(request.request_id),
            Expr::val(fingerprint.as_slice()),
        ])
        .expect("the profile, request and fingerprint fill all insert columns")
        .returning_col("id")
        .build_sqlx(PostgresQueryBuilder);
    let id = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut *tx)
        .await?;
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
    let (sql, args) = Query::insert()
        .into_table(DESIGNS)
        .columns(["profile_id", "id", "position", "details"])
        .select_from(next_design)
        .expect("the next design fills all insert columns")
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    if request.target.is_some() {
        link(&mut tx, owner, id, request.target).await?;
    }
    tx.commit().await?;
    Ok((id, true))
}

pub(super) async fn update(pool: &PgPool, owner: Uuid, request: Update) -> Result<Uuid, ApiError> {
    let mut tx = pool.begin().await?;
    let (sql, args) = Query::update()
        .table(QUEUES)
        .value("revision", Func::cust("gen_random_uuid"))
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("revision").eq(request.revision))
        .returning_col("revision")
        .build_sqlx(PostgresQueryBuilder);
    let revision = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(CONFLICT)?;
    match request.change {
        Change::Edit { id, details } => edit(&mut tx, owner, id, details).await?,
        Change::Link { id, target } => link(&mut tx, owner, id, target).await?,
        Change::Move { id, before } => move_before(&mut tx, owner, id, before).await?,
        Change::SetAside { id } => transition(&mut tx, owner, id, "active", "set_aside").await?,
        Change::Resume { id } => transition(&mut tx, owner, id, "set_aside", "active").await?,
        Change::Complete { id } => transition(&mut tx, owner, id, "active", "completed").await?,
        Change::Reopen { id } => transition(&mut tx, owner, id, "completed", "active").await?,
        Change::Remove { id } => {
            let (sql, args) = Query::delete()
                .from_table(DESIGNS)
                .cond_where(design(owner, id))
                .returning_col("id")
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(MISSING)?;
        }
    }
    tx.commit().await?;
    Ok(revision)
}

async fn edit(
    tx: &mut PgTransaction<'_>,
    owner: Uuid,
    id: Uuid,
    changes: Map<String, Value>,
) -> Result<(), ApiError> {
    let (sql, args) = Query::select()
        .column("details")
        .from(DESIGNS)
        .cond_where(design(owner, id))
        .build_sqlx(PostgresQueryBuilder);
    let Json(current) = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(MISSING)?;
    let details = Details::edited(current, changes)?;
    let (sql, args) = Query::update()
        .table(DESIGNS)
        .value("details", encode_details(details)?)
        .cond_where(design(owner, id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn link(
    tx: &mut PgTransaction<'_>,
    owner: Uuid,
    id: Uuid,
    target: Option<Target>,
) -> Result<(), ApiError> {
    let target = target.as_ref();
    if let Some(link) = target {
        link.validate()?;
    }
    let (sql, args) = Query::update()
        .table(DESIGNS)
        .value("project_id", target.map(|t| t.project_id))
        .value("model_id", target.and_then(|t| t.model_id))
        .value("revision_id", target.and_then(|t| t.revision_id))
        .value("snapshot_id", target.and_then(|t| t.snapshot_id))
        .cond_where(design(owner, id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    require_available(tx, owner, id).await
}

// Serialize the action with membership removal. Reading the view alone could
// see the previous membership while a revocation is waiting to commit.
async fn require_available(
    tx: &mut PgTransaction<'_>,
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
    let (sql, args) = Query::select()
        .expr(Expr::val(1))
        .from(LIST)
        .cond_where(design(owner, id))
        .and_where(Expr::col("available"))
        .and_where(
            Expr::col("project_id")
                .is_null()
                .or(Expr::exists(membership)),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(MISSING)?;
    Ok(())
}

async fn transition(
    tx: &mut PgTransaction<'_>,
    owner: Uuid,
    id: Uuid,
    from: &str,
    to: &str,
) -> Result<(), ApiError> {
    let (sql, args) = Query::select()
        .column("status")
        .from(DESIGNS)
        .cond_where(design(owner, id))
        .build_sqlx(PostgresQueryBuilder);
    let status: String = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(MISSING)?;
    if status != from {
        return Err(CONFLICT);
    }
    if to == "active" {
        require_available(tx, owner, id).await?;
    }
    let (sql, args) = Query::update()
        .table(DESIGNS)
        .value("status", to)
        .cond_where(design(owner, id))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn move_before(
    tx: &mut PgTransaction<'_>,
    owner: Uuid,
    id: Uuid,
    before: Option<Uuid>,
) -> Result<(), ApiError> {
    if before == Some(id) {
        return Err(ApiError::invalid(
            "Choose a different design to move before.",
        ));
    }
    // Reuse only active slots. Set-aside and completed items keep their places.
    let (sql, args) = Query::select()
        .columns(["id", "position"])
        .from(DESIGNS)
        .and_where(Expr::col("profile_id").eq(owner))
        .and_where(Expr::col("status").eq("active"))
        .order_by("position", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let rows: Vec<(Uuid, i64)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut **tx)
        .await?;
    let (mut ids, positions): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    let from = ids.iter().position(|&item| item == id).ok_or(MISSING)?;
    ids.remove(from);
    let to = match before {
        Some(anchor) => ids.iter().position(|&item| item == anchor).ok_or(MISSING)?,
        None => ids.len(),
    };
    ids.insert(to, id);
    // Unnest the arrays together so each design gets its matching slot in one update.
    let slots = Query::select()
        .expr(Expr::asterisk())
        .from_function(
            Func::cust("unnest")
                .arg(Expr::val(ids).cast_as("uuid[]"))
                .arg(Expr::val(positions).cast_as("bigint[]")),
            "slots",
        )
        .take();
    let next = CommonTableExpression::new()
        .table_name("next")
        .columns(["id", "pos"])
        .query(slots)
        .to_owned();
    let (sql, args) = Query::update()
        .with_cte(WithClause::new().cte(next).to_owned())
        .table(DESIGNS)
        .from("next")
        .value("position", Expr::col(("next", "pos")))
        .and_where(Expr::col((DESIGNS, "profile_id")).eq(owner))
        .and_where(Expr::col((DESIGNS, "id")).equals(("next", "id")))
        .and_where(Expr::col((DESIGNS, "position")).ne(Expr::col(("next", "pos"))))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
