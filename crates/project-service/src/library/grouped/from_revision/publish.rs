use serde_json::Value;
use sqlx::{PgTransaction, types::Json};
use uuid::Uuid;

use super::super::SavedEntry;
use super::{ApiError, Destination, Receipt, Request, StagedFile, rights, store};

#[derive(sqlx::FromRow)]
pub(super) struct Credit {
    own: bool,
    supplied: Value,
    embedded: Value,
    sources: Option<Value>,
}

impl Request {
    pub(super) async fn credit(&self, tx: &mut PgTransaction<'_>) -> Result<Credit, ApiError> {
        let credit: Credit = sqlx::query_as(include_str!("credit.sql"))
            .bind(self.selection.source.revision_id)
            .fetch_one(&mut **tx)
            .await?;
        if !credit.own && self.selection.permission.own() {
            return Err(rights::unresolved());
        }
        if credit.sources.is_none() {
            return Err(ApiError::size_limit());
        }
        Ok(credit)
    }

    async fn destination(&self, tx: &mut PgTransaction<'_>) -> Result<(Uuid, &str), ApiError> {
        Ok(match &self.selection.destination {
            Destination::New { title } => {
                let (id, _) =
                    store::create_private(tx, self.profile, title, self.selection.location_id)
                        .await?;
                (id, "Model 1")
            }
            Destination::NewModel {
                project_id, name, ..
            } => (*project_id, name.as_str()),
        })
    }

    pub(super) async fn publish(
        mut self,
        tx: &mut PgTransaction<'_>,
        file: &StagedFile,
    ) -> Result<Receipt, ApiError> {
        let access = self.authorize(tx).await?;
        let credit = self.credit(tx).await?;
        self.selection.permission.limit_to(&access);
        let (project_id, name) = self.destination(tx).await?;
        let (model, file_id) =
            store::initial_file(tx, project_id, name, &file.original.file_name).await?;
        let entry = SavedEntry {
            id: self.selection.import_id,
            file_id,
            revision_id: Uuid::new_v4(),
            model_id: Some(model),
            member: None,
            bundle_sha256: None,
        };
        let revision = entry.revision_id;
        sqlx::query(
            "insert into project_file_revisions
                (id,file_id,saved_by,origin,source_revision_id,original,manifest,manifest_sha256,
                 source_url,creator,license)
             select $1,$2,$3,'revision',id,original,manifest,manifest_sha256,
                    $5->>'source_url',$5->>'creator',$5->>'license'
             from project_file_revisions where id=$4 and original=$6 returning id",
        )
        .bind(revision)
        .bind(entry.file_id)
        .bind(self.profile)
        .bind(self.selection.source.revision_id)
        .bind(&credit.supplied)
        .bind(Json(&file.original))
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(super::conflict)?;
        let review = self.selection.permission.save(tx, revision).await?;
        credit.record(tx, revision, review).await?;
        if matches!(self.selection.destination, Destination::New { .. }) {
            store::anchor(
                tx,
                self.profile,
                self.selection.import_id,
                revision,
                Some(&self.intent),
                file.embedded.as_ref().map(|info| (info, None)),
            )
            .await?;
        }
        let receipt = Receipt {
            project_id,
            entries: Json(vec![entry]),
        };
        receipt
            .record(tx, self.profile, self.selection.import_id, &self.intent)
            .await?;
        Ok(receipt)
    }
}

impl Credit {
    async fn record(
        self,
        tx: &mut PgTransaction<'_>,
        revision: Uuid,
        review: Uuid,
    ) -> Result<(), ApiError> {
        sqlx::query(
            "insert into project_revision_credits (revision_id,review_id,attribution)
             select id,$2,jsonb_build_object('method','revision','acquired_at',saved_at,
                'user',$3::jsonb,'embedded',$4::jsonb,'source_credits',$5::jsonb)
             from project_file_revisions where id=$1",
        )
        .bind(revision)
        .bind(review)
        .bind(self.supplied)
        .bind(self.embedded)
        .bind(self.sources)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}
