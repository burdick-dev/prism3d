use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Seek};

use axum::extract::Multipart;
use axum::extract::multipart::Field;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::plan::{Entry, MAX_FILES, Plan};
use super::{ApiError, Library, Limits, Profile, StagedFile, upload};
use crate::library::{bundle, files, inbox};

struct Source {
    name: String,
    file: File,
}

pub(super) struct Sources {
    loose: BTreeMap<Uuid, Source>,
    bundle: Option<Source>,
    remaining: u64,
}

async fn read_plan(mut field: Field<'_>) -> Result<Plan, ApiError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(upload::multipart_failed)? {
        if bytes.len() + chunk.len() > crate::library::rights::REVIEW_BYTES {
            return Err(ApiError::size_limit());
        }
        bytes.extend_from_slice(&chunk);
    }
    Plan::read(&bytes)
}

pub(super) async fn receive(
    mut body: Multipart,
    limits: Limits,
) -> Result<(Plan, Sources), ApiError> {
    let mut plan = None;
    let mut sources = Sources {
        loose: BTreeMap::new(),
        bundle: None,
        remaining: limits.archive_bytes,
    };
    while let Some(field) = body.next_field().await.map_err(upload::multipart_failed)? {
        if (field.name(), field.file_name()) == (Some("plan"), None) && plan.is_none() {
            plan = Some(read_plan(field).await?);
            continue;
        }
        let name = files::file_name(field.file_name().unwrap_or_default())?;
        let key = field.name().unwrap_or_default().to_owned();
        let file = upload::spool(field, sources.remaining).await?;
        sources.remaining -= size(&file)?;
        sources.add(&key, Source { name, file })?;
    }
    Ok((
        plan.ok_or_else(|| ApiError::invalid("Review the import plan."))?,
        sources,
    ))
}

fn size(file: &File) -> Result<u64, ApiError> {
    file.metadata()
        .map(|m| m.len())
        .map_err(|_| ApiError::local("size grouped upload"))
}

fn mismatch() -> ApiError {
    ApiError::invalid("The files and ZIP members must match the reviewed selection exactly.")
}

impl Source {
    fn digest(&mut self) -> Result<(&str, String), ApiError> {
        let mut hash = Sha256::new();
        self.file
            .rewind()
            .and_then(|()| io::copy(&mut self.file, &mut hash))
            .and_then(|_| self.file.rewind())
            .map_err(|_| ApiError::local("fingerprint grouped upload"))?;
        Ok((&self.name, hex::encode(hash.finalize())))
    }
}

impl Sources {
    fn add(&mut self, key: &str, source: Source) -> Result<(), ApiError> {
        if key == "bundle" {
            return self.add_bundle(source);
        }
        let id = Uuid::parse_str(key).map_err(|_| mismatch())?;
        if self.loose.len() >= MAX_FILES || self.loose.insert(id, source).is_some() {
            return Err(mismatch());
        }
        Ok(())
    }

    fn add_bundle(&mut self, source: Source) -> Result<(), ApiError> {
        if self.bundle.is_some() || files::extension(&source.name) != "zip" {
            return Err(mismatch());
        }
        self.bundle = Some(source);
        Ok(())
    }

    // Hash the submitted archive itself. Even a truncated retry must conflict
    // before decoding, and changing the reviewed paths is not a matching retry.
    pub fn identify(mut self, plan: &Plan) -> Result<Identified, ApiError> {
        let mut loose = BTreeMap::new();
        for (id, source) in &mut self.loose {
            loose.insert(id, source.digest()?);
        }
        let bundle = self.bundle.as_mut().map(Source::digest).transpose()?;
        let bytes = serde_json::to_vec(&("grouped:v1", plan, loose, &bundle))
            .map_err(|_| ApiError::internal("encode grouped intent"))?;
        Ok(Identified {
            intent: Sha256::digest(bytes).into(),
            bundle_sha256: bundle.map(|(_, sha)| sha),
            sources: self,
        })
    }

    // Inbox identity is already in the fingerprinted plan. Only open a
    // server file after checking the receipt, review and destination.
    pub async fn resolve_inboxes(
        &mut self,
        state: &Library,
        profile: Profile,
        entries: &[Entry],
    ) -> Result<(), ApiError> {
        for entry in entries {
            let Some(item) = &entry.inbox else { continue };
            if self.loose.contains_key(&entry.id) {
                return Err(mismatch());
            }
            let file = inbox::snapshot(
                state,
                profile,
                &item.name,
                &item.file_name,
                &item.version,
                self.remaining,
            )
            .await?;
            self.remaining = self
                .remaining
                .checked_sub(size(&file)?)
                .ok_or_else(ApiError::size_limit)?;
            self.loose.insert(
                entry.id,
                Source {
                    name: item.file_name.clone(),
                    file,
                },
            );
        }
        Ok(())
    }

    fn unpack(&mut self, limits: &mut Limits) -> Result<BTreeMap<String, File>, ApiError> {
        // Reserve all originals before decoding any profile. The order of
        // entries must not affect how much of the expansion budget remains.
        for source in self.loose.values() {
            reserve(limits, &source.file)?;
        }
        let members = match self.bundle.take() {
            Some(source) => bundle::unpack(source.file, *limits)?,
            None => BTreeMap::new(),
        };
        for file in members.values() {
            reserve(limits, file)?;
        }
        Ok(members)
    }

    pub fn stage(
        mut self,
        entries: &[Entry],
        mut limits: Limits,
    ) -> Result<Vec<StagedFile>, ApiError> {
        let mut members = self.unpack(&mut limits)?;
        if self.loose.len() + members.len() != entries.len() {
            return Err(mismatch());
        }
        // Removing one input per distinct entry proves exact coverage.
        let mut files = Vec::new();
        for entry in entries {
            let source = match &entry.member {
                Some(path) => Source {
                    name: path.rsplit('/').next().ok_or_else(mismatch)?.to_owned(),
                    file: members.remove(path).ok_or_else(mismatch)?,
                },
                None => self.loose.remove(&entry.id).ok_or_else(mismatch)?,
            };
            files.push(stage_file(source, &mut limits)?);
        }
        Ok(files)
    }
}

pub(super) struct Identified {
    pub intent: [u8; 32],
    pub bundle_sha256: Option<String>,
    pub sources: Sources,
}

fn reserve(limits: &mut Limits, file: &File) -> Result<(), ApiError> {
    limits.expanded_bytes = limits
        .expanded_bytes
        .checked_sub(size(file)?)
        .ok_or_else(ApiError::size_limit)?;
    Ok(())
}

fn stage_file(source: Source, limits: &mut Limits) -> Result<StagedFile, ApiError> {
    let name = upload::design_name(&source.name)?;
    let file = StagedFile::stage(source.file, name, *limits)?;
    // A print profile consumes both its exact archive and its decoded parts.
    if let Some(package) = &file.parts {
        let parts = package.manifest().parts();
        limits.entries -= parts.len();
        limits.expanded_bytes -= parts.iter().map(|part| part.size()).sum::<u64>();
    }
    Ok(file)
}
