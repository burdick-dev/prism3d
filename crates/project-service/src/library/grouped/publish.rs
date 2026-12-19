use std::collections::BTreeSet;

use sqlx::PgTransaction;
use sqlx::types::Json;
use uuid::Uuid;

use super::plan::{Destination, Entry, Target};
use super::{ApiError, Receipt, Request, SavedEntry, Staged, StagedFile, conflict, intake, store};
use crate::library::{Import, files, rights};

struct DestinationIds {
    project: Uuid,
    initial: Option<Initial>,
}

struct Initial {
    entry: Uuid,
    model: Uuid,
    saved: files::Saved,
}

impl Request {
    fn save<'a>(
        &self,
        destination: &DestinationIds,
        target: Target,
        file: &'a StagedFile,
    ) -> files::Save<'a> {
        let (model, parent) = match target {
            Target::InitialModel {} => (destination.initial.as_ref().map(|i| i.model), None),
            Target::Project {} => (None, None),
            Target::Model { model_id } => (Some(model_id), None),
            Target::Revision { parent_revision_id } => (None, Some(parent_revision_id)),
        };
        files::Save::grouped(destination.project, self.profile, file, model, parent)
    }

    pub(super) async fn check_targets(
        &self,
        tx: &mut PgTransaction<'_>,
        files: &[StagedFile],
    ) -> Result<(), ApiError> {
        let Destination::Existing { project_id, .. } = self.plan.destination else {
            return Ok(());
        };
        let destination = DestinationIds {
            project: project_id,
            initial: None,
        };
        let mut updates = BTreeSet::new();
        for (entry, file) in self.plan.entries.iter().zip(files) {
            let save = self.save(&destination, entry.target, file);
            if let Some(id) = save.check_targets(tx).await?
                && !updates.insert(id)
            {
                return Err(ApiError::invalid("Choose only one update per file."));
            }
        }
        Ok(())
    }

    async fn destination(
        &self,
        tx: &mut PgTransaction<'_>,
        group: &mut Staged,
    ) -> Result<DestinationIds, ApiError> {
        let (entry, title) = match &self.plan.destination {
            Destination::Existing { project_id, .. } => {
                return Ok(DestinationIds {
                    project: *project_id,
                    initial: None,
                });
            }
            Destination::New {
                initial_entry_id,
                title,
            } => (*initial_entry_id, title.clone()),
        };
        let staged = self
            .plan
            .initial_file(&group.files)
            .ok_or_else(|| ApiError::invalid("Choose the initial file."))?;
        let first = self
            .plan
            .entries
            .iter()
            .find(|item| item.id == entry)
            .ok_or_else(|| ApiError::invalid("Choose the initial file."))?;
        let claims = first.attribution.as_ref();
        let upload = Import {
            mode: if first.permission.as_ref().is_some_and(|p| !p.own()) {
                intake::Mode::Attributed
            } else {
                intake::Mode::OwnDesign
            },
            method: first.method(),
            import_id: self.plan.import_id,
            location_id: Some(self.plan.location_id),
            title,
            source_url: claims.and_then(|c| c.source_url.clone()),
            creator: claims.and_then(|c| c.creator.clone()),
            license: claims.and_then(|c| c.license.clone()),
            file_name: staged.original.file_name.clone(),
            discovery: None,
        };
        let first = store::FirstFile {
            upload,
            embedded: group.embedded.take(),
            staged,
            intent: Some(&self.intent),
        };
        let project = store::insert(tx, self.profile, first, self.plan.location_id).await?;
        let file_id = project
            .file_id
            .ok_or_else(|| ApiError::internal("identify initial file"))?;
        let model = sqlx::query_scalar("select model_id from project_files where id=$1")
            .bind(file_id)
            .fetch_one(&mut **tx)
            .await?;
        Ok(DestinationIds {
            project: project.id,
            initial: Some(Initial {
                entry,
                model,
                saved: files::Saved {
                    file_id,
                    revision_id: project.revision_id,
                },
            }),
        })
    }

    fn result(&self, entry: &Entry, saved: &files::Saved) -> SavedEntry {
        SavedEntry {
            id: entry.id,
            file_id: saved.file_id,
            revision_id: saved.revision_id,
            model_id: None,
            member: entry.member.clone(),
            bundle_sha256: entry.member.as_ref().and(self.bundle_sha256.clone()),
        }
    }

    pub(super) async fn publish(
        &self,
        tx: &mut PgTransaction<'_>,
        mut group: Staged,
    ) -> Result<Receipt, ApiError> {
        let destination = self.destination(tx, &mut group).await?;
        let mut entries = Vec::new();
        for (entry, file) in self.plan.entries.iter().zip(&group.files) {
            let result = if let Some(first) = &destination.initial
                && first.entry == entry.id
            {
                self.result(entry, &first.saved)
            } else {
                let save = self.save(&destination, entry.target, file);
                self.result(entry, &save.publish_upload(tx).await?)
            };
            rights::record(
                tx,
                result.revision_id,
                entry.method(),
                entry.attribution.as_ref(),
                file.embedded.as_ref(),
                entry.permission.as_ref(),
            )
            .await?;
            entries.push(result);
        }
        let receipt = Receipt {
            project_id: destination.project,
            entries: Json(entries),
        };
        receipt
            .record(tx, self.profile, self.plan.import_id, &self.intent)
            .await?;
        Ok(receipt)
    }
}

impl Receipt {
    pub(super) async fn replay(
        tx: &mut PgTransaction<'_>,
        profile: Uuid,
        id: Uuid,
        intent: &[u8],
    ) -> Result<Option<Self>, ApiError> {
        let Some(record) = intake::lookup(tx, profile, id).await? else {
            return Ok(None);
        };
        if record.intent_sha256.as_deref() != Some(intent) {
            return Err(conflict());
        }
        Ok(Some(Self {
            project_id: record.project_id,
            entries: record.entries.ok_or_else(conflict)?,
        }))
    }

    pub(super) async fn record(
        &self,
        tx: &mut PgTransaction<'_>,
        profile: Uuid,
        id: Uuid,
        intent: &[u8],
    ) -> Result<(), ApiError> {
        sqlx::query(
            "insert into project_grouped_imports (profile_id,import_id,project_id,intent_sha256,entries)
             values ($1,$2,$3,$4,$5)",
        )
        .bind(profile)
        .bind(id)
        .bind(self.project_id)
        .bind(intent)
        .bind(&self.entries)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}
