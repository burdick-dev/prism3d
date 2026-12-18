mod files;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use super::{ApiError, Library};
use crate::Profile;

#[derive(Clone, Default)]
pub(crate) struct Inboxes(Arc<BTreeMap<String, Folder>>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Folder {
    path: PathBuf,
    access: Access,
}

#[derive(Deserialize)]
enum Access {
    #[serde(rename = "workshop")]
    Workshop,
    #[serde(untagged)]
    Profiles(Vec<Uuid>),
}

impl Folder {
    fn valid(&self, name: &str, roots: &[&Path]) -> bool {
        crate::config::valid_root(name, &self.path)
            && !matches!(&self.access, Access::Profiles(ids) if ids.is_empty())
            && !roots
                .iter()
                .any(|root| root.starts_with(&self.path) || self.path.starts_with(root))
    }

    fn allows(&self, profile: Profile) -> bool {
        match &self.access {
            Access::Workshop => true,
            Access::Profiles(ids) => ids.contains(&profile.0),
        }
    }
}

impl Inboxes {
    pub(crate) fn parse(raw: &str, storage: &BTreeMap<String, PathBuf>) -> Result<Self, String> {
        const INVALID: &str = "PROJECT_INBOXES must map names to separate absolute directories with explicit workshop or profile access";
        let folders: BTreeMap<String, Folder> = serde_json::from_str(raw).map_err(|_| INVALID)?;
        let mut roots: Vec<_> = storage.values().map(PathBuf::as_path).collect();
        for (name, folder) in &folders {
            if !folder.valid(name, &roots) {
                return Err(INVALID.into());
            }
            roots.push(&folder.path);
        }
        Ok(Self(Arc::new(folders)))
    }

    pub(super) fn names(&self, profile: Profile) -> Vec<String> {
        self.0
            .iter()
            .filter(|(_, folder)| folder.allows(profile))
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn root(&self, profile: Profile, name: &str) -> Option<&Path> {
        self.0
            .get(name)
            .filter(|folder| folder.allows(profile))
            .map(|folder| folder.path.as_path())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    name: String,
}

pub(super) async fn list(
    State(state): State<Library>,
    profile: Profile,
    query: Result<Query<Request>, QueryRejection>,
) -> Result<Json<files::Listing>, ApiError> {
    let Query(request) = query.map_err(|_| ApiError::invalid("Choose an Inbox."))?;
    let path = state
        .inboxes
        .root(profile, &request.name)
        .ok_or(ApiError(StatusCode::NOT_FOUND, "Inbox not found."))?;
    files::list(path, state.limits.archive_bytes)
        .await
        .map(Json)
}

pub(super) async fn snapshot(
    state: &Library,
    profile: Profile,
    inbox: &str,
    file_name: &str,
    version: &str,
) -> Result<std::fs::File, ApiError> {
    let path = state
        .inboxes
        .root(profile, inbox)
        .ok_or_else(|| ApiError::invalid("Choose an available Inbox."))?;
    files::snapshot(path, file_name, version, state.limits.archive_bytes).await
}
