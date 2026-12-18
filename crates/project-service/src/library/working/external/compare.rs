//! Classify observations against the server's path ledger. Retired copies
//! still identify a base revision, but their absence is not a deletion.
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Model, Observed};
use crate::library::{files, storage};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Modified,
    New,
    Renamed,
    Missing,
    Conflict,
    Pending,
}

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    pub kind: Kind,
    pub path: String,
    pub previous_path: Option<String>,
    pub file_id: Option<Uuid>,
    pub revision_id: Option<Uuid>,
    pub revision_number: Option<i32>,
    pub size: u64,
    pub sha256: Option<String>,
    pub model_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
pub(super) struct Tracked {
    pub path: String,
    pub file_id: Uuid,
    pub revision_id: Uuid,
    pub revision_number: i32,
    pub model_id: Option<Uuid>,
    pub size: i64,
    pub sha256: String,
    #[sqlx(skip)]
    pub current: bool,
}

impl Tracked {
    fn change(&self, kind: Kind) -> Change {
        Change {
            kind,
            path: self.path.clone(),
            previous_path: None,
            file_id: Some(self.file_id),
            revision_id: Some(self.revision_id),
            revision_number: Some(self.revision_number),
            size: self.size as u64,
            sha256: Some(self.sha256.clone()),
            model_id: self.model_id,
        }
    }

    fn observed(&self, item: &Observed) -> Option<Change> {
        if item.sha256.as_ref() == Some(&self.sha256) && item.size == self.size as u64 {
            return None;
        }
        let kind = if !item.settled || item.sha256.is_none() {
            Kind::Pending
        } else if self.current {
            Kind::Modified
        } else {
            Kind::Conflict
        };
        let mut change = self.change(kind);
        change.size = item.size;
        change.sha256 = item.sha256.clone().filter(|_| item.settled);
        Some(change)
    }
}

fn untracked(item: Observed, models: &[Model]) -> Option<Change> {
    if item.size == 0 {
        return None;
    }
    let parent = item.path.rsplit_once('/').map(|(folder, _)| folder);
    let model = models
        .iter()
        .find(|model| Some(model.path.as_str()) == parent);
    let hash = item.sha256.filter(|_| item.settled);
    Some(Change {
        kind: if hash.is_some() {
            Kind::New
        } else {
            Kind::Pending
        },
        path: item.path,
        previous_path: None,
        file_id: None,
        revision_id: None,
        revision_number: None,
        size: item.size,
        sha256: hash,
        model_id: model.map(|model| model.id),
    })
}

// An unsafe parent or a file replaced by a directory is not restorable.
fn blocked<T>(path: &str, leaves: &BTreeMap<String, T>) -> bool {
    let prefix = format!("{path}/");
    leaves
        .range(prefix.clone()..)
        .next()
        .is_some_and(|(key, _)| key.starts_with(&prefix))
        || path
            .match_indices('/')
            .any(|(index, _)| leaves.contains_key(&path[..index]))
}

pub(super) fn compare(
    tracked: Vec<Tracked>,
    observed: Vec<Observed>,
    models: &[Model],
) -> Vec<Change> {
    let mut identities = HashMap::new();
    let mut paths = HashSet::new();
    let mut current = BTreeMap::new();
    for item in &tracked {
        *identities
            .entry(identity(&item.path, &item.sha256))
            .or_insert(0) += 1;
        paths.insert(item.path.as_str());
        if item.current {
            current.insert(item.path.to_lowercase(), ());
        }
    }
    let leaves: BTreeMap<_, _> = observed
        .into_iter()
        .map(|item| (item.path.clone(), item))
        .collect();
    let mut changes = Vec::new();
    for item in &tracked {
        if !storage::eligible_working_path(&item.path) {
            continue;
        }
        if let Some(found) = leaves.get(&item.path) {
            changes.extend(item.observed(found));
        } else if item.current {
            let mut change = item.change(Kind::Missing);
            if blocked(&item.path, &leaves) {
                change.kind = Kind::Pending;
                change.sha256 = None;
            }
            changes.push(change);
        }
    }
    for (path, item) in leaves {
        if let Some(hash) = &item.sha256 {
            *identities.entry(identity(&path, hash)).or_insert(0) += 1;
        }
        if !paths.contains(path.as_str()) {
            changes.extend(untracked(item, models));
        }
    }
    // A restored file and a new file must never require the same path to be
    // both a directory and a regular file, even on case-insensitive storage.
    for change in &mut changes {
        if blocked(&change.path.to_lowercase(), &current) {
            change.kind = Kind::Pending;
            change.sha256 = None;
        }
    }
    pair_moves(&mut changes, &identities);
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
}

fn identity(path: &str, hash: &str) -> (String, String) {
    let name = path.rsplit('/').next().unwrap_or_default();
    (hash.to_owned(), files::extension(name))
}

fn pair_moves(changes: &mut Vec<Change>, counts: &HashMap<(String, String), usize>) {
    // Only one known source and one observed destination, never a guess
    // between equal-content files. The writer still confirms the move.
    let candidates: HashMap<_, _> = changes
        .iter()
        .filter(|change| change.kind == Kind::New)
        .filter_map(|change| {
            Some((
                identity(&change.path, change.sha256.as_ref()?),
                change.path.clone(),
            ))
        })
        .collect();
    let mut paired = HashSet::new();
    for change in changes
        .iter_mut()
        .filter(|change| change.kind == Kind::Missing)
    {
        let Some(hash) = &change.sha256 else { continue };
        let key = identity(&change.path, hash);
        let Some(path) = candidates.get(&key) else {
            continue;
        };
        if counts.get(&key) != Some(&2) {
            continue;
        }
        change.kind = Kind::Renamed;
        change.previous_path = Some(std::mem::replace(&mut change.path, path.clone()));
        paired.insert(path);
    }
    changes.retain(|change| change.kind != Kind::New || !paired.contains(&change.path));
}
