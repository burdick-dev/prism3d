use std::collections::HashMap;
use std::fs::File;
use std::io::Seek;

use serde::Serialize;
use sqlx::PgTransaction;
use sqlx::types::Json;
use uuid::Uuid;

use super::paths::{Paths, SupportFolders};
use super::{ApiError, Publication, Working};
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
    pub(super) async fn load(tx: &mut PgTransaction<'_>, work: &Working) -> Result<Self, ApiError> {
        let models =
            sqlx::query_as("select id, name from project_models where project_id=$1 order by id")
                .bind(work.id)
                .fetch_all(&mut **tx)
                .await?;
        // Revision number is the save order within one file, not ancestry.
        // A branch saved from an older parent can be the newest working copy.
        let files = sqlx::query_as(
            "select f.id, f.model_id, f.kind, coalesce(f.working_path,'') as path,
                    coalesce(r.original->>'file_name',f.file_name) as file_name,
                    r.id as revision_id, r.revision_number, r.parent_revision_id, r.origin, a.attribution,
                    l.derivation, r.original is null as rebuilt,
                    coalesce((r.original->>'size')::bigint,0) as size,
                    coalesce(r.original->>'sha256','') as sha256
             from project_files f
             join lateral (
                 select id, revision_number, parent_revision_id, origin, original
                 from project_file_revisions where file_id=f.id order by revision_number desc limit 1
             ) r on true
             join project_revision_credits a on a.revision_id=r.id
             left join project_revision_lineage l on l.revision_id=r.id
             where f.project_id=$1 order by f.id",
        )
        .bind(work.id)
        .fetch_all(&mut **tx)
        .await?;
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
        tx: &mut PgTransaction<'_>,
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
        tx: &mut PgTransaction<'_>,
    ) -> Result<(), ApiError> {
        let work = publication.work;
        let reserved = sqlx::query_as(
            "select path, revision_id from project_working_paths where project_id=$1 and location_id=$2",
        )
        .bind(work.id)
        .bind(work.location_id)
        .fetch_all(&mut **tx)
        .await?;
        self.layout(&work.folders, Paths::previous(reserved));
        // Trust only server-recorded progress for this binding. Re-reading
        // editable copies here would turn a retry into external change detection.
        let prior: HashMap<String, (i64, String)> = sqlx::query_as::<_, (String, i64, String)>(
            "select path, size, sha256 from project_working_paths where project_id=$1 and copied_to=$2 and location_id=$3",
        )
        .bind(work.id)
        .bind(work.location_revision)
        .bind(work.location_id)
        .fetch_all(&mut **tx)
        .await?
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

impl Entry {
    fn byte_size(&self) -> Result<u64, ApiError> {
        u64::try_from(self.size).map_err(ApiError::internal_cause("read working file size"))
    }

    async fn publish(
        &mut self,
        publication: &mut Publication<'_>,
        tx: &mut PgTransaction<'_>,
    ) -> Result<(), ApiError> {
        let work = publication.work;
        // Autocommit both steps outside the publisher's advisory-lock
        // transaction. FK locks must end before I/O and an interrupted
        // manifest must never release a name that may already be in use.
        sqlx::query(
            "insert into project_working_paths (project_id, path, revision_id, location_id)
             values ($1, $2, $3, $4) on conflict do nothing",
        )
        .bind(work.id)
        .bind(&self.path)
        .bind(self.revision_id)
        .bind(work.location_id)
        .execute(publication.pool)
        .await?;
        let file = self.content(publication, tx).await?;
        // The project can move or change while we fetch the original.
        work.check_current(tx).await?;
        let path = format!("{}/{}", work.directory(), self.path);
        publication
            .backend
            .publish_working(&path, file, self.byte_size()?, &self.sha256)
            .await?;
        sqlx::query(
            "update project_working_paths set copied_to=$4, size=$5, sha256=$6
             where project_id=$1 and path=$2 and revision_id=$3 and location_id=$7",
        )
        .bind(work.id)
        .bind(&self.path)
        .bind(self.revision_id)
        .bind(work.location_revision)
        .bind(self.size)
        .bind(&self.sha256)
        .bind(work.location_id)
        .execute(publication.pool)
        .await?;
        Ok(())
    }

    async fn content(
        &mut self,
        publication: &mut Publication<'_>,
        tx: &mut PgTransaction<'_>,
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
        let (file, _) =
            original::download(original, publication.backend, &publication.lease).await?;
        Ok(file)
    }

    async fn rebuild(
        &mut self,
        publication: &Publication<'_>,
        tx: &mut PgTransaction<'_>,
    ) -> Result<File, ApiError> {
        let (package, digest): (Json<Package>, Vec<u8>) = sqlx::query_as(
            "select manifest, manifest_sha256 from project_file_revisions where id=$1",
        )
        .bind(self.revision_id)
        .fetch_one(&mut **tx)
        .await?;
        store::verify_manifest(Some(&package), Some(&digest))?;
        let (mut file, size) = download::rebuild(
            publication.backend,
            package.0,
            publication.limits,
            &publication.lease,
        )
        .await?;
        let (file, hash) = with_codec(publication.lease.clone(), move || {
            let hash = three_mf::copy_and_hash(&mut file, &mut std::io::sink(), "rebuilt", size)
                .map_err(ApiError::local_cause("hash rebuilt working file"))?;
            file.rewind()
                .map_err(ApiError::local_cause("rewind rebuilt working file"))?;
            Ok((file, hash))
        })
        .await?;
        self.size =
            i64::try_from(size).map_err(ApiError::internal_cause("size rebuilt working file"))?;
        self.sha256 = hash.to_string();
        Ok(file)
    }
}
