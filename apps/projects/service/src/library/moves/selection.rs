//! Projects' complete, metadata-only precondition for a tier move.

use std::collections::BTreeMap;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use digest_io::IoWrapper;
use futures_util::{TryStreamExt, stream::BoxStream};
use prism3d_contracts::storage::objects_v1::{ObjectRef, StorageError, VERSION};
use sea_query::{Asterisk, Expr, ExprTrait, LockType, Order, Query, SelectStatement};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::records;
use crate::database::{Engine, Transaction, expressions, query_tx};
use crate::library::managed::{self, ManagedStorage};
use crate::three_mf::{BlobKey, Manifest};

pub(super) struct Selection {
    pub(super) fingerprint: [u8; 32],
    pub(super) references: Vec<ObjectRef>,
    pub(super) revisions: Vec<records::Key>,
    pub(super) eligible_since: SystemTime,
}

pub(super) async fn select(
    tx: &mut Transaction<'_>,
    storage: &ManagedStorage,
    project: Uuid,
    location: Uuid,
    lock: bool,
) -> Result<Selection, StorageError> {
    let lineage: Option<(Uuid, i32)> =
        query_tx!(tx, managed::binding(), query_as_with, fetch_optional).map_err(database)?;
    if lineage != Some((storage.lineage, i32::from(VERSION))) {
        return Err(StorageError::Uncertain);
    }
    let query = Query::select()
        .columns(["location_revision", "working_generation"])
        .from("projects")
        .and_where(Expr::col("id").eq(project))
        .and_where(Expr::col("location_id").eq(location))
        .take();
    let binding: (Uuid, i64) = query_tx!(tx, query, query_as_with, fetch_optional)
        .map_err(database)?
        .ok_or(StorageError::Conflict)?;
    let mut fingerprint = Fingerprint {
        hash: IoWrapper(Sha256::new()),
        project,
        lock: lock && tx.engine() == Engine::Postgres,
    };
    fingerprint.record("project", (project, location, binding))?;

    // The caller locks the project and writer first. Lock each FK parent
    // before reading its children in a fresh PostgreSQL statement.
    let members = fingerprint
        .related("project_members", "profile_id")
        .columns(["profile_id", "access"])
        .take();
    fingerprint
        .rows::<(Uuid, String)>("member", query_tx!(tx, members, query_as_with, fetch))
        .await?;
    let files = fingerprint
        .related("project_files", "id")
        .columns(["id", "model_id", "kind", "file_name", "working_path"])
        .take();
    fingerprint
        .rows::<File>("file", query_tx!(tx, files, query_as_with, fetch))
        .await?;
    let (objects, eligible_since, revisions) = fingerprint.history(tx).await?;
    fingerprint.holds(tx).await?;
    fingerprint.snapshots(tx).await?;
    let references = fingerprint.publications(tx, location, objects).await?;
    Ok(Selection {
        fingerprint: fingerprint.hash.0.finalize().into(),
        references,
        revisions,
        eligible_since,
    })
}

type File = (Uuid, Option<Uuid>, String, String, Option<String>);
type Objects = BTreeMap<BlobKey, u64>;

fn include(objects: &mut Objects, digest: BlobKey, size: u64) -> Result<(), StorageError> {
    if objects.insert(digest, size).is_some_and(|old| old != size) {
        return Err(StorageError::Unverified);
    }
    Ok(())
}

fn verify(objects: &Objects, key: &BlobKey, reference: ObjectRef) -> Result<(), StorageError> {
    if reference.content.sha256 != key.bytes() || objects.get(key) != Some(&reference.content.bytes)
    {
        return Err(StorageError::Unverified);
    }
    Ok(())
}

struct Fingerprint {
    hash: IoWrapper<Sha256>,
    project: Uuid,
    lock: bool,
}

impl Fingerprint {
    // Each tagged JSON array is self-delimiting, including nullable fields
    // and arbitrary filenames. Never hash a database's JSON representation.
    fn record(&mut self, tag: &str, row: impl Serialize) -> Result<(), StorageError> {
        serde_json::to_writer(&mut self.hash, &(tag, row)).map_err(unverified)
    }

    fn related(&self, table: &'static str, key: &'static str) -> SelectStatement {
        let mut query = Query::select();
        query
            .from(table)
            .and_where(Expr::col("project_id").eq(self.project))
            .order_by(key, Order::Asc);
        if self.lock {
            query.lock(LockType::Update);
        }
        query
    }

    async fn rows<T: Serialize>(
        &mut self,
        tag: &str,
        mut rows: BoxStream<'_, sqlx::Result<T>>,
    ) -> Result<(), StorageError> {
        while let Some(row) = rows.try_next().await.map_err(database)? {
            self.record(tag, row)?;
        }
        Ok(())
    }

    async fn history(
        &mut self,
        tx: &mut Transaction<'_>,
    ) -> Result<(Objects, SystemTime, Vec<records::Key>), StorageError> {
        let mut query = records::revision_query(tx.engine(), self.project, self.lock);
        query.columns([
            ("r", "saved_at"),
            ("r", "pinned"),
            ("r", "parent_revision_id"),
            ("r", "revision_number"),
            ("r", "source_revision_id"),
            ("r", "source_artifact_id"),
        ]);
        let mut rows: BoxStream<'_, sqlx::Result<Retained>> =
            query_tx!(tx, query, query_as_with, fetch);
        let mut objects = Objects::new();
        let mut revisions = Vec::new();
        let mut latest = None;
        while let Some(row) = rows.try_next().await.map_err(database)? {
            let (key, manifest) = row
                .revision
                .checked()
                .map_err(|_mismatch| StorageError::Unverified)?;
            latest = std::cmp::max(latest, Some(row.saved_at));
            self.record(
                "revision",
                (
                    &key,
                    row.saved_at.timestamp_micros(),
                    row.pinned,
                    row.parent_revision_id,
                    row.revision_number,
                    row.source_revision_id,
                    row.source_artifact_id,
                ),
            )?;
            let original = key.original.iter().map(|o| (o.sha256, o.size));
            let parts = manifest
                .iter()
                .flat_map(Manifest::parts)
                .map(|part| (part.digest(), part.size()));
            for (digest, size) in original.chain(parts) {
                include(&mut objects, digest, size)?;
            }
            revisions.push(key);
        }
        let latest = latest.ok_or(StorageError::Conflict)?;
        Ok((objects, latest.into(), revisions))
    }

    async fn holds(&mut self, tx: &mut Transaction<'_>) -> Result<(), StorageError> {
        // A late print record can promote even a released row without
        // taking the project lock. Lock those too, but count only active holds.
        let query = self
            .related("project_production_references", "id")
            .columns(["id", "profile_id", "revision_id", "plate_number"])
            .expr_as(Expr::col("state").cast_as("text"), "state")
            .expr_as(
                expressions::epoch_micros(tx.engine(), Expr::col("created_at")),
                "created",
            )
            .expr_as(
                expressions::epoch_micros(tx.engine(), Expr::col("changed_at")),
                "changed",
            )
            .take();
        let mut rows: BoxStream<'_, sqlx::Result<Hold>> =
            query_tx!(tx, query, query_as_with, fetch);
        while let Some(hold) = rows.try_next().await.map_err(database)? {
            if hold.state != "released" {
                self.record("hold", hold)?;
            }
        }
        Ok(())
    }

    async fn snapshots(&mut self, tx: &mut Transaction<'_>) -> Result<(), StorageError> {
        let snapshots = self
            .related("project_snapshots", "id")
            .column(Asterisk)
            .expr_as(
                expressions::epoch_micros(tx.engine(), Expr::col("created_at")),
                "created",
            )
            .take();
        self.rows::<Snapshot>("snapshot", query_tx!(tx, snapshots, query_as_with, fetch))
            .await?;
        let models = self
            .related("project_snapshot_models", "snapshot_id")
            .columns(["snapshot_id", "model_id", "name"])
            .order_by("model_id", Order::Asc)
            .take();
        self.rows::<(Uuid, Uuid, String)>(
            "snapshot_model",
            query_tx!(tx, models, query_as_with, fetch),
        )
        .await?;
        let entries = self
            .related("project_snapshot_entries", "snapshot_id")
            .column(Asterisk)
            .order_by("revision_id", Order::Asc)
            .take();
        self.rows::<Entry>(
            "snapshot_entry",
            query_tx!(tx, entries, query_as_with, fetch),
        )
        .await
    }

    async fn publications(
        &mut self,
        tx: &mut Transaction<'_>,
        location: Uuid,
        objects: Objects,
    ) -> Result<Vec<ObjectRef>, StorageError> {
        // Resolve the Projects journal in bounded batches on this transaction,
        // not one ManagedStorage::reference round trip per part.
        if objects.is_empty() {
            return Err(StorageError::Unverified);
        }
        let keys: Vec<_> = objects.keys().copied().collect();
        let mut references = Vec::with_capacity(keys.len());
        for batch in keys.chunks(managed::DIGEST_BATCH) {
            let mut query = managed::published(location.into(), batch);
            query.order_by("digest", Order::Asc);
            if self.lock {
                query.lock(LockType::Share);
            }
            let rows = query_tx!(tx, query, query_as_with, fetch_all).map_err(database)?;
            if rows.len() != batch.len() {
                return Err(StorageError::Unverified);
            }
            for (key, row) in batch.iter().zip(rows) {
                let reference = managed::publication(row).map_err(unverified)?;
                verify(&objects, key, reference)?;
                self.record(
                    "object",
                    (Uuid::from(reference.object), key, reference.content.bytes),
                )?;
                references.push(reference);
            }
        }
        Ok(references)
    }
}

#[derive(sqlx::FromRow)]
struct Retained {
    #[sqlx(flatten)]
    revision: records::Revision,
    saved_at: DateTime<Utc>,
    pinned: bool,
    parent_revision_id: Option<Uuid>,
    revision_number: i32,
    source_revision_id: Option<Uuid>,
    source_artifact_id: Option<Uuid>,
}

#[derive(sqlx::FromRow, Serialize)]
struct Hold {
    id: Uuid,
    profile_id: Uuid,
    revision_id: Uuid,
    plate_number: Option<i64>,
    state: String,
    created: i64,
    changed: i64,
}

#[derive(sqlx::FromRow, Serialize)]
struct Snapshot {
    id: Uuid,
    generation: i64,
    created_by: Uuid,
    created: i64,
    request_id: Uuid,
    name: String,
    description: Option<String>,
    created_as_release: bool,
    released_by: Option<Uuid>,
    title: String,
    source_url: Option<String>,
    creator: Option<String>,
    license: Option<String>,
}

#[derive(sqlx::FromRow, Serialize)]
struct Entry {
    snapshot_id: Uuid,
    file_id: Uuid,
    model_id: Option<Uuid>,
    revision_id: Uuid,
    selected: bool,
    derivation_id: Option<Uuid>,
}

pub(super) fn database(error: sqlx::Error) -> StorageError {
    tracing::warn!(code = ?error.as_database_error().and_then(|e| e.code()), "project tier journal error");
    StorageError::Uncertain
}

fn unverified(error: impl std::fmt::Display) -> StorageError {
    tracing::warn!(%error, "Cannot verify Projects tier selection");
    StorageError::Unverified
}
