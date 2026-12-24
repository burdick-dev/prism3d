use std::collections::HashSet;

use prism3d_storage::registry::Location as EnrolledLocation;
use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, LockBehavior, LockType, OnConflict, Query};
use uuid::Uuid;

use super::{LOCATIONS, delete_unused, distinct_from};
use crate::database::expressions::folded;
use crate::database::{Engine, Transaction, query_tx};
use crate::library::{ApiError, settings::conflict};

pub(in crate::library::settings) async fn project_destinations(
    tx: &mut Transaction<'_>,
    enrolled: &[EnrolledLocation],
) -> Result<bool, ApiError> {
    match tx {
        Transaction::Postgres(tx) => Ok(project_batch(tx, enrolled).await?),
        Transaction::Sqlite(_) => {
            // Keep the whole Storage snapshot under the same Projects writer
            // reservation, without a bind-count limit on the number of locations.
            let mut changed = false;
            for location in enrolled {
                changed |= project_location(tx, location).await?;
            }
            Ok(changed)
        }
    }
}

async fn project_batch(
    tx: &mut sqlx::PgTransaction<'_>,
    enrolled: &[EnrolledLocation],
) -> Result<bool, sqlx::Error> {
    let ids: Vec<Uuid> = enrolled.iter().map(|location| location.id.into()).collect();
    let names: Vec<&str> = enrolled
        .iter()
        .map(|location| location.name.as_str())
        .collect();
    let revisions: Vec<Uuid> = enrolled
        .iter()
        .map(|location| location.revision.into())
        .collect();
    // The typed parallel arrays become one named relation for the null-safe,
    // changed-only projection. Keep the batch and its upsert in one statement.
    // ast-grep-ignore: owner-handwritten-query
    let changed = sqlx::query(
        "insert into project_storage_locations (id,name,kind,storage_revision)
         select enrolled.id, enrolled.name, 'managed', enrolled.revision
         from unnest($1::uuid[],$2::text[],$3::uuid[]) as enrolled(id,name,revision)
         left join project_storage_locations saved on saved.id=enrolled.id
         where saved.id is null or (saved.kind='managed' and
             (saved.name, saved.storage_revision) is distinct from (enrolled.name, enrolled.revision))
         on conflict (id) do update set name=excluded.name, storage_revision=excluded.storage_revision",
    )
    .bind(ids)
    .bind(names)
    .bind(revisions)
    .execute(&mut **tx)
    .await?;
    Ok(changed.rows_affected() != 0)
}

async fn project_location(
    tx: &mut Transaction<'_>,
    location: &EnrolledLocation,
) -> Result<bool, sqlx::Error> {
    let id = Uuid::from(location.id);
    let revision = Uuid::from(location.revision);
    // A case-only rename still changes the projected spelling. Never replace
    // a legacy binding or attempt to insert when the row is already current.
    let exact_name = Expr::cust_with_expr("(? COLLATE BINARY)", Expr::col("name"));
    let saved = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(Expr::col("id").eq(id))
        .and_where(
            Expr::col("kind").ne("managed").or(exact_name
                .eq(location.name.as_str())
                .and(distinct_from(Expr::col("storage_revision"), Expr::val(revision)).not())),
        )
        .take();
    let proposed = Query::select()
        .exprs([
            Expr::val(id),
            Expr::val(location.name.as_str()),
            Expr::val("managed"),
            Expr::val(revision),
            tx.now(),
        ])
        .and_where(Expr::exists(saved).not())
        .take();
    let changed = query_tx!(
        tx,
        Query::insert()
            .into_table(LOCATIONS)
            .columns(["id", "name", "kind", "storage_revision", "created_at"])
            .select_from(proposed)
            .expect("the projection supplies all five location fields")
            .on_conflict(
                OnConflict::column("id")
                    .update_columns(["name", "storage_revision"])
                    .to_owned(),
            ),
        query_with,
        execute
    )?;
    Ok(changed.rows_affected() != 0)
}

pub(in crate::library::settings) async fn prune_destinations(
    tx: &mut Transaction<'_>,
    enrolled: &[EnrolledLocation],
    is_initial: impl Fn(Uuid) -> bool,
) -> Result<bool, ApiError> {
    let ids = enrolled.iter().map(|location| Uuid::from(location.id));
    let mut candidates = Query::select();
    candidates
        .column("id")
        .from(LOCATIONS)
        .and_where(Expr::col("kind").eq("managed"));
    let mut present = HashSet::new();
    match tx.engine() {
        Engine::Postgres => {
            candidates
                .and_where(Expr::col("id").ne(PgFunc::all(ids.collect::<Vec<_>>())))
                .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
        }
        Engine::Sqlite => present.extend(ids),
    }
    let absent: Vec<Uuid> = query_tx!(tx, candidates, query_scalar_with, fetch_all)?;
    let mut changed = false;
    for id in absent {
        if !present.contains(&id) && !is_initial(id) && !tx.location_pinned(id) {
            changed |= delete_unused(tx, id).await?;
        }
    }
    Ok(changed)
}

// A missing row still fenced by a writer can keep its name until the next sync.
// Never commit a Storage name change that this Projects projection would reject.
pub(in crate::library::settings) async fn check_projected_name(
    tx: &mut Transaction<'_>,
    name: &str,
    same_id: Option<Uuid>,
) -> Result<(), ApiError> {
    let engine = tx.engine();
    let held = Query::select()
        .expr(1_i32)
        .from(LOCATIONS)
        .and_where(distinct_from(Expr::col("id"), Expr::val(same_id)))
        .and_where(folded(engine, Expr::col("name")).eq(folded(engine, Expr::val(name.trim()))))
        .take();
    let held: bool = query_tx!(
        tx,
        Query::select().expr(Expr::exists(held)),
        query_scalar_with,
        fetch_one
    )?;
    if held { Err(conflict()) } else { Ok(()) }
}
