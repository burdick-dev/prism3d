use std::collections::HashMap;
use std::fs::File;
use std::io::Seek;

use sea_query::{Expr, ExprTrait, OnConflict, Order, Query, SelectStatement};
use serde::Serialize;
use sqlx::types::Json;
use uuid::Uuid;

use super::paths::{Paths, SupportFolders};
use super::{ApiError, Publication, REVISIONS, WORKING_PATHS, Working, queries};
use crate::database::{Transaction, query_pool, query_tx};
use crate::library::{download, original, storage::MANIFEST_LIMIT, store, with_codec};
use crate::three_mf::{self, Manifest as Package};

#[derive(Serialize)]
pub(super) struct Manifest {
    schema_version: u8,
    project_id: Uuid,
    generation: i64,
    title: String,
    source_url: Option<String>,
    creator: Option<String>,
    license: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attribution_source: Option<&'static str>,
    models: Vec<Model>,
    files: Vec<Entry>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Model {
    id: Uuid,
    name: String,
    #[sqlx(skip)]
    path: String,
}

#[derive(Serialize, sqlx::FromRow)]
struct Entry {
    id: Uuid,
    model_id: Option<Uuid>,
    kind: String,
    file_name: String,
    revision_id: Uuid,
    revision_number: i32,
    parent_revision_id: Option<Uuid>,
    origin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    attribution: Option<serde_json::Value>,
    derivation: Option<serde_json::Value>,
    rebuilt: bool,
    size: i64,
    sha256: String,
    path: String,
}

impl Manifest {
    pub(super) async fn load(tx: &mut Transaction<'_>, work: &Working) -> Result<Self, ApiError> {
        let query = Query::select()
            .columns(["id", "name"])
            .from("project_models")
            .and_where(Expr::col("project_id").eq(work.id))
            .order_by("id", Order::Asc)
            .take();
        let models = query_tx!(tx, query, query_as_with, fetch_all)?;
        let query = queries::manifest_entries(tx.engine(), work.id);
        let files = query_tx!(tx, query, query_as_with, fetch_all)?;
        Ok(Self {
            schema_version: 1,
            project_id: work.id,
            generation: work.generation,
            title: work.title.clone(),
            source_url: work.source_url.clone(),
            creator: work.creator.clone(),
            license: work.license.clone(),
            attribution_source: None,
            models,
            files,
        })
    }

    pub(super) fn bytes(&mut self) -> Result<Vec<u8>, ApiError> {
        let encode_error = |_| ApiError::internal("encode working directory manifest");
        if self.attribution_source.is_none() {
            let bytes = serde_json::to_vec_pretty(self).map_err(encode_error)?;
            if bytes.len() <= MANIFEST_LIMIT {
                return Ok(bytes);
            }
            // Credit is all-or-nothing in this projection. History keeps every claim.
            for entry in &mut self.files {
                entry.attribution = None;
            }
        }
        self.compact_bytes()
    }

    pub(super) fn interim_bytes(mut self, license_url: Option<&str>) -> Option<Vec<u8>> {
        if self.license.is_some() {
            return None;
        }
        self.license = Some(license_url?.to_owned());
        // A variant beyond the old limit could never have been published.
        self.bytes().ok()
    }

    fn compact_bytes(&mut self) -> Result<Vec<u8>, ApiError> {
        let encode_error = |_| ApiError::internal("encode working directory manifest");
        // Check the original pretty schema-v1 budget even after a rebuild.
        // Compact only the fallback so its marker cannot displace a valid base.
        self.attribution_source = None;
        if serde_json::to_vec_pretty(self).map_err(encode_error)?.len() > MANIFEST_LIMIT {
            return Err(ApiError::invalid("The project manifest exceeds 4 MiB."));
        }
        self.attribution_source = Some("revision_id");
        let bytes = serde_json::to_vec(self).map_err(encode_error)?;
        if bytes.len() > MANIFEST_LIMIT {
            return Err(ApiError::invalid("The project manifest exceeds 4 MiB."));
        }
        Ok(bytes)
    }

    pub(super) async fn stage_restore(
        &mut self,
        publication: &mut Publication<'_>,
        tx: &mut Transaction<'_>,
        revision: Uuid,
        expected: &str,
    ) -> Result<File, ApiError> {
        let entry = self
            .files
            .iter_mut()
            .find(|file| file.revision_id == revision)
            .ok_or_else(super::external::stale)?;
        let file = entry.content(publication, tx).await?;
        if entry.sha256 != expected {
            return Err(super::external::stale());
        }
        Ok(file)
    }

    pub(super) async fn publish(
        &mut self,
        publication: &mut Publication<'_>,
        tx: &mut Transaction<'_>,
    ) -> Result<(), ApiError> {
        let work = publication.work;
        let query = working_paths(work).columns(["path", "revision_id"]).take();
        let reserved = query_tx!(tx, query, query_as_with, fetch_all)?;
        self.layout(&work.folders, Paths::previous(reserved));
        // Trust only server-recorded progress for this binding. Re-reading
        // editable copies here would turn a retry into external change detection.
        let query = working_paths(work)
            .columns(["path", "size", "sha256"])
            .and_where(Expr::col("copied_to").eq(work.location_revision))
            .take();
        let prior: Vec<(String, i64, String)> = query_tx!(tx, query, query_as_with, fetch_all)?;
        let prior: HashMap<_, _> = prior
            .into_iter()
            .map(|(path, size, hash)| (path, (size, hash)))
            .collect();
        // Bound the document before writing any copies, and again after
        // filling in hashes of pre-original, reconstructed packages.
        self.bytes()?;
        for entry in &mut self.files {
            if let Some((size, hash)) = prior.get(&entry.path) {
                entry.size = *size;
                entry.sha256.clone_from(hash);
                continue;
            }
            entry.publish(publication, tx).await?;
        }
        Ok(())
    }

    fn reserve_external_paths(&mut self, paths: &mut Paths) {
        for file in self.files.iter_mut().filter(|file| !file.path.is_empty()) {
            if !paths.prefer(&file.path, file.revision_id) {
                file.path.clear();
            }
        }
    }

    fn layout(&mut self, folders: &SupportFolders, mut paths: Paths) {
        self.reserve_external_paths(&mut paths);
        let mut models = HashMap::new();
        for model in &mut self.models {
            model.path = paths.model(&model.name);
            models.insert(model.id, model.path.as_str());
        }
        for file in self.files.iter_mut().filter(|file| file.path.is_empty()) {
            let model = file.model_id.and_then(|id| models.get(&id).copied());
            let folder = folders.folder(&file.kind, model);
            file.path = paths.file(
                folder,
                &file.file_name,
                file.revision_number,
                file.revision_id,
            );
        }
    }
}

fn working_paths(work: &Working) -> SelectStatement {
    Query::select()
        .from(WORKING_PATHS)
        .and_where(Expr::col("project_id").eq(work.id))
        .and_where(Expr::col("location_id").eq(work.location_id))
        .take()
}

impl Entry {
    fn byte_size(&self) -> Result<u64, ApiError> {
        u64::try_from(self.size).map_err(ApiError::internal_cause("read working file size"))
    }

    async fn publish(
        &mut self,
        publication: &mut Publication<'_>,
        tx: &mut Transaction<'_>,
    ) -> Result<(), ApiError> {
        let work = publication.work;
        // Autocommit both steps outside the publisher's advisory-lock
        // transaction. FK locks must end before I/O and an interrupted
        // manifest must never release a name that may already be in use.
        let query = Query::insert()
            .into_table(WORKING_PATHS)
            .columns(["project_id", "path", "revision_id", "location_id"])
            .values_panic([
                Expr::val(work.id),
                Expr::val(self.path.as_str()),
                Expr::val(self.revision_id),
                Expr::val(work.location_id),
            ])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .take();
        tx.during_io(async { query_pool!(publication.pool, query, query_with, execute) })
            .await?;
        let file = self.content(publication, tx).await?;
        // The project can move or change while we fetch the original.
        work.check_current(tx).await?;
        let path = format!("{}/{}", work.directory(), self.path);
        tx.during_io(publication.backend.publish_working(
            &path,
            file,
            self.byte_size()?,
            &self.sha256,
        ))
        .await?;
        let query = Query::update()
            .table(WORKING_PATHS)
            .value("copied_to", work.location_revision)
            .value("size", self.size)
            .value("sha256", self.sha256.as_str())
            .and_where(Expr::col("project_id").eq(work.id))
            .and_where(Expr::col("path").eq(self.path.as_str()))
            .and_where(Expr::col("revision_id").eq(self.revision_id))
            .and_where(Expr::col("location_id").eq(work.location_id))
            .take();
        tx.during_io(async { query_pool!(publication.pool, query, query_with, execute) })
            .await?;
        Ok(())
    }

    async fn content(
        &mut self,
        publication: &mut Publication<'_>,
        tx: &mut Transaction<'_>,
    ) -> Result<File, ApiError> {
        if let Some((_, file)) = publication
            .incoming
            .take_if(|(id, _)| *id == self.revision_id)
        {
            return Ok(file);
        }
        if self.rebuilt {
            return self.rebuild(publication, tx).await;
        }
        let original = original::Original {
            file_name: self.file_name.clone(),
            size: self.byte_size()?,
            sha256: serde_json::from_value(self.sha256.clone().into())
                .map_err(ApiError::storage_cause("read working file digest"))?,
        };
        let (file, _) = tx
            .during_io(original::download(
                original,
                publication.backend,
                &publication.lease,
            ))
            .await?;
        Ok(file)
    }

    async fn rebuild(
        &mut self,
        publication: &Publication<'_>,
        tx: &mut Transaction<'_>,
    ) -> Result<File, ApiError> {
        let query = Query::select()
            .columns(["manifest", "manifest_sha256"])
            .from(REVISIONS)
            .and_where(Expr::col("id").eq(self.revision_id))
            .take();
        let (package, digest): (Json<Package>, Vec<u8>) =
            query_tx!(tx, query, query_as_with, fetch_one)?;
        store::verify_manifest(Some(&package), Some(&digest))?;
        let (file, hash, size) = tx
            .during_io(async {
                let (mut file, size) = download::rebuild(
                    publication.backend,
                    package.0,
                    publication.limits,
                    &publication.lease,
                )
                .await?;
                with_codec(publication.lease.clone(), move || {
                    let hash =
                        three_mf::copy_and_hash(&mut file, &mut std::io::sink(), "rebuilt", size)
                            .map_err(ApiError::local_cause("hash rebuilt working file"))?;
                    file.rewind()
                        .map_err(ApiError::local_cause("rewind rebuilt working file"))?;
                    Ok((file, hash, size))
                })
                .await
            })
            .await?;
        self.size =
            i64::try_from(size).map_err(ApiError::internal_cause("size rebuilt working file"))?;
        self.sha256 = hash.to_string();
        Ok(file)
    }
}
