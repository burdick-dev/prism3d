use std::collections::BTreeSet;

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgTransaction, types::Json};
use uuid::Uuid;

use super::plan::{Destination, Entry, Target};
use super::{ApiError, Receipt, Request, SavedEntry, Staged, StagedFile, conflict, intake, store};
use crate::library::{Import, credit, files};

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
            mode: self.plan.origin(),
            method: first.method(),
            import_id: self.plan.import_id,
            location_id: Some(self.plan.location_id),
            title,
            source_url: claims.and_then(|c| c.source_url.clone()),
            creator: claims.and_then(|c| c.creator.clone()),
            license: claims.and_then(|c| c.license.clone()),
            file_name: staged.original.file_name.clone(),
            discovery: self.plan.discovery.clone(),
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
        let (sql, args) = Query::select()
            .column("model_id")
            .from("project_files")
            .and_where(Expr::col("id").eq(file_id))
            .build_sqlx(PostgresQueryBuilder);
        let model = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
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
            credit::record(
                tx,
                result.revision_id,
                entry.method(),
                entry.attribution.as_ref(),
                file.embedded.as_ref(),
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
        let entries = serde_json::to_value(&self.entries.0)
            .map_err(ApiError::internal_cause("encode grouped import entries"))?;
        let (sql, args) = Query::insert()
            .into_table("project_grouped_imports")
            .columns([
                "profile_id",
                "import_id",
                "project_id",
                "intent_sha256",
                "entries",
            ])
            .values_panic([
                Expr::val(profile),
                Expr::val(id),
                Expr::val(self.project_id),
                Expr::val(intent),
                Expr::val(entries),
            ])
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }
}
