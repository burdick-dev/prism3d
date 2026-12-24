//! Keeping each profile's model choices: a preferred model and an optional backup per feature,
//! each on a connection, replaced together. A connection's removal takes its choices with it.
//!
//! SQLite reserves the writer before reading. PostgreSQL first locks the profile and feature's
//! choices, then share-locks each connection it keeps or chooses. Concurrent edits to different
//! roles cannot undo each other, and moves or removals serialize against choosing a connection.

use prism3d_host_db::{Engine, Pool, Read, Transaction, query_read, query_tx};
use sea_query::{Condition, Expr, ExprTrait, JoinType, LockType, OnConflict, Query};
use uuid::Uuid;

use super::Kind;
use crate::ai::store::{PROVIDERS, known_kind, usable_by};

const CHOICES: &str = "ai_model_choices";

/// A feature a person chooses models for.
#[derive(Debug, Clone, Copy)]
pub enum Feature {
    Invoice,
}

impl Feature {
    fn name(self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
        }
    }
}

/// A model chosen on the connection `provider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub provider: Uuid,
    pub model: String,
}

/// A choice with the connection it is on: whose it is, its kind and address.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Held {
    pub role: String,
    pub provider: Uuid,
    pub kind: Kind,
    pub address: Option<String>,
    /// Whether the connection is the workshop's rather than the person's own.
    pub shared: bool,
    pub model: String,
}

impl Held {
    pub fn chosen(&self) -> Chosen {
        Chosen {
            provider: self.provider,
            model: self.model.clone(),
        }
    }
}

/// Starts a change to `profile`'s choices for `feature`, once no other change to them is running.
pub async fn begin(
    pool: &Pool,
    profile: Uuid,
    feature: Feature,
) -> Result<Transaction<'static>, sqlx::Error> {
    let mut change = pool.begin().await?;
    if change.engine() == Engine::Postgres {
        // Keep the existing lock key so older processes serialize against us too.
        let lock = Expr::cust_with_exprs(
            "pg_advisory_xact_lock(hashtextextended($1::text || ':' || $2, 0))",
            [profile.into(), feature.name().into()],
        );
        let statement = Query::select().expr(lock).take();
        query_tx!(&mut change, statement, query_with, execute)?;
    }
    Ok(change)
}

fn for_feature(profile: Uuid, feature: Feature) -> Condition {
    Condition::all()
        .add(Expr::col((CHOICES, "profile_id")).eq(profile))
        .add(Expr::col((CHOICES, "feature")).eq(feature.name()))
}

/// The preferred and backup models `profile` chose for `feature`. A backup whose preferred model
/// went with its connection is the preferred one now.
pub async fn read(
    source: Read<'_, '_>,
    profile: Uuid,
    feature: Feature,
) -> Result<(Option<Held>, Option<Held>), sqlx::Error> {
    let statement = Query::select()
        .columns([
            (CHOICES, "role"),
            (CHOICES, "model"),
            (PROVIDERS, "kind"),
            (PROVIDERS, "address"),
        ])
        .expr_as(Expr::col((CHOICES, "provider_id")), "provider")
        .expr_as(Expr::col((PROVIDERS, "owner_id")).is_null(), "shared")
        .from(CHOICES)
        .join(
            JoinType::InnerJoin,
            PROVIDERS,
            Expr::col((PROVIDERS, "id")).equals((CHOICES, "provider_id")),
        )
        .cond_where(for_feature(profile, feature))
        .and_where(known_kind((PROVIDERS, "kind")))
        .take();
    let held: Vec<Held> = query_read!(source, statement, query_as_with, fetch_all)?;
    let take = |wanted: &str| held.iter().find(|held| held.role == wanted).cloned();
    Ok(promoted(take("preferred"), take("backup")))
}

/// Holds the connections `profile`'s choices for `feature` are on until the change ends. A move or
/// removal that was running has finished by then, so a read after this sees the choices it took.
pub async fn hold(
    change: &mut Transaction<'_>,
    profile: Uuid,
    feature: Feature,
) -> Result<(), sqlx::Error> {
    if change.engine() == Engine::Sqlite {
        return Ok(());
    }
    let chosen = Query::select()
        .column("provider_id")
        .from(CHOICES)
        .cond_where(for_feature(profile, feature))
        .take();
    let statement = Query::select()
        .expr(1)
        .from(PROVIDERS)
        .and_where(Expr::col("id").in_subquery(chosen))
        .lock(LockType::Share)
        .take();
    query_tx!(change, statement, query_with, execute).map(drop)
}

/// Which of `ids` are connections `profile` may use, each held until the transaction ends.
pub async fn usable(
    change: &mut Transaction<'_>,
    profile: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let statement = Query::select()
        .column("id")
        .from(PROVIDERS)
        .and_where(Expr::col("id").is_in(ids.iter().copied()))
        .cond_where(usable_by(profile))
        .lock(LockType::Share)
        .take();
    query_tx!(change, statement, query_scalar_with, fetch_all)
}

/// A backup without a preferred model becomes the preferred one.
pub fn promoted<T>(preferred: Option<T>, backup: Option<T>) -> (Option<T>, Option<T>) {
    match preferred {
        Some(preferred) => (Some(preferred), backup),
        None => (backup, None),
    }
}

/// Replaces `profile`'s choices for `feature` with `preferred` and `backup`. A choice on a kind a
/// newer version added stays unless its role is given a choice here.
pub async fn save(
    change: &mut Transaction<'_>,
    profile: Uuid,
    feature: Feature,
    preferred: Option<Chosen>,
    backup: Option<Chosen>,
) -> Result<(), sqlx::Error> {
    let known_providers = Query::select()
        .column("id")
        .from(PROVIDERS)
        .and_where(known_kind("kind"))
        .take();
    let statement = Query::delete()
        .from_table(CHOICES)
        .cond_where(for_feature(profile, feature))
        .and_where(Expr::col("provider_id").in_subquery(known_providers))
        .take();
    query_tx!(&mut *change, statement, query_with, execute)?;

    let rows = [("preferred", preferred), ("backup", backup)]
        .into_iter()
        .filter_map(|(role, chosen)| {
            let chosen = chosen?;
            Some([
                profile.into(),
                feature.name().into(),
                role.into(),
                chosen.provider.into(),
                chosen.model.into(),
                change.now(),
            ])
        })
        .collect::<Vec<[Expr; 6]>>();
    if rows.is_empty() {
        return Ok(());
    }
    let statement = Query::insert()
        .into_table(CHOICES)
        .columns([
            "profile_id",
            "feature",
            "role",
            "provider_id",
            "model",
            "updated_at",
        ])
        .values_from_panic(rows)
        .on_conflict(
            OnConflict::columns(["profile_id", "feature", "role"])
                .update_columns(["provider_id", "model", "updated_at"])
                .to_owned(),
        )
        .take();
    query_tx!(change, statement, query_with, execute).map(drop)
}

/// Removes every choice on the connection `provider`, for everyone who made one.
pub async fn forget(change: &mut Transaction<'_>, provider: Uuid) -> Result<(), sqlx::Error> {
    let statement = Query::delete()
        .from_table(CHOICES)
        .and_where(Expr::col("provider_id").eq(provider))
        .take();
    query_tx!(change, statement, query_with, execute).map(drop)
}

#[cfg(test)]
mod tests;
