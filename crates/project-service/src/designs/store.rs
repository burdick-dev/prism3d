use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::types::Json;
use sqlx::{PgPool, PgTransaction};
use uuid::Uuid;

use super::input::{Change, Create, Details, Page, Target, Update};
use super::{ApiError, CONFLICT, MISSING};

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

pub(super) async fn list(pool: &PgPool, owner: Uuid, page: Page) -> Result<Queue, ApiError> {
    let mut tx = pool.begin().await?;
    // Writers take the queue row first. Read its version and items together,
    // without manufacturing a queue just because someone opened Workspace.
    let revision = sqlx::query_scalar(
        "select revision from project_design_queues where profile_id=$1 for share",
    )
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?;
    let position = match (page.after, page.revision) {
        (None, None) => 0_i64,
        (Some(id), Some(expected)) if revision == Some(expected) => {
            sqlx::query_scalar("select position from project_designs where profile_id=$1 and id=$2")
                .bind(owner)
                .bind(id)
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
    let mut items: Vec<Item> = sqlx::query_as(
        "select id, status, details,
            case when not available then '{\"unavailable\":true}'::jsonb
                 when project_id is not null then jsonb_strip_nulls(jsonb_build_object(
                    'project_id', project_id, 'model_id', model_id,
                    'revision_id', revision_id, 'snapshot_id', snapshot_id))
            end as target
         from project_design_list where profile_id=$1 and position>$2 order by position limit $3",
    )
    .bind(owner)
    .bind(position)
    // One row past the page shows whether another page follows.
    .bind(i64::try_from(PAGE_SIZE + 1).unwrap_or(i64::MAX))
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
    let bytes = serde_json::to_vec(&request)
        .map_err(|_encode_error| ApiError::invalid("Invalid design."))?;
    let fingerprint = Sha256::digest(bytes);
    let mut tx = pool.begin().await?;
    sqlx::query(
        "insert into project_design_queues (profile_id) values ($1)
         on conflict (profile_id) do update set revision=gen_random_uuid()",
    )
    .bind(owner)
    .execute(&mut *tx)
    .await?;
    let receipt: Option<(Option<Uuid>, bool)> = sqlx::query_as(
        "select d.id, r.fingerprint=$3 from project_design_receipts r
         left join project_designs d using (profile_id,id)
         where r.profile_id=$1 and r.request_id=$2",
    )
    .bind(owner)
    .bind(request.request_id)
    .bind(fingerprint.as_slice())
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
    let id = sqlx::query_scalar(
        "insert into project_design_receipts (profile_id, request_id, fingerprint)
         values ($1,$2,$3) returning id",
    )
    .bind(owner)
    .bind(request.request_id)
    .bind(fingerprint.as_slice())
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "insert into project_designs (profile_id, id, position, details)
         select $1, $2, coalesce(max(position),0)+1, $3 from project_designs where profile_id=$1",
    )
    .bind(owner)
    .bind(id)
    .bind(Json(request.details))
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
    let revision = sqlx::query_scalar(
        "update project_design_queues set revision=gen_random_uuid()
         where profile_id=$1 and revision=$2 returning revision",
    )
    .bind(owner)
    .bind(request.revision)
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
            sqlx::query("delete from project_designs where profile_id=$1 and id=$2 returning id")
                .bind(owner)
                .bind(id)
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
    let Json(current) =
        sqlx::query_scalar("select details from project_designs where profile_id=$1 and id=$2")
            .bind(owner)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(MISSING)?;
    let details = Details::edited(current, changes)?;
    sqlx::query("update project_designs set details=$3 where profile_id=$1 and id=$2")
        .bind(owner)
        .bind(id)
        .bind(Json(details))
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
    sqlx::query(
        "update project_designs set project_id=$3,model_id=$4,revision_id=$5,snapshot_id=$6
         where profile_id=$1 and id=$2",
    )
    .bind(owner)
    .bind(id)
    .bind(target.map(|t| t.project_id))
    .bind(target.and_then(|t| t.model_id))
    .bind(target.and_then(|t| t.revision_id))
    .bind(target.and_then(|t| t.snapshot_id))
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
    sqlx::query(
        "select from project_design_list d
         where d.profile_id=$1 and d.id=$2 and d.available
           and (d.project_id is null or exists (
               select from project_members m
               where m.profile_id=$1 and m.project_id=d.project_id for share
           ))",
    )
    .bind(owner)
    .bind(id)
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
    let status: String =
        sqlx::query_scalar("select status from project_designs where profile_id=$1 and id=$2")
            .bind(owner)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(MISSING)?;
    if status != from {
        return Err(CONFLICT);
    }
    if to == "active" {
        require_available(tx, owner, id).await?;
    }
    sqlx::query("update project_designs set status=$3 where profile_id=$1 and id=$2")
        .bind(owner)
        .bind(id)
        .bind(to)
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
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "select id, position from project_designs
         where profile_id=$1 and status='active' order by position",
    )
    .bind(owner)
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
    sqlx::query(
        "update project_designs d set position=next.pos
         from unnest($2::uuid[], $3::bigint[]) as next(id,pos)
         where d.profile_id=$1 and d.id=next.id and d.position<>next.pos",
    )
    .bind(owner)
    .bind(ids)
    .bind(positions)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
