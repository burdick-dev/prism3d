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
    pub kind: String,
    pub revision_age: i64,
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
            // Sizes are stored from `u64` values that fit; a damaged negative row reads as empty.
            size: u64::try_from(self.size).unwrap_or_default(),
            sha256: Some(self.sha256.clone()),
            model_id: self.model_id,
        }
    }

    fn classify(&self, leaves: &BTreeMap<String, Observed>) -> Option<Change> {
        if !storage::eligible_working_path(&self.path) {
            return None;
        }
        if let Some(item) = leaves.get(&self.path) {
            return self.observed(item);
        }
        self.current.then(|| {
            let mut change = self.change(Kind::Missing);
            if blocked(&self.path, leaves) {
                change.mark_pending();
            }
            change
        })
    }

    fn edit_kind(&self, item: &Observed) -> Kind {
        if !item.settled() || item.sha256.is_none() {
            Kind::Pending
        } else if self.current {
            Kind::Modified
        } else {
            Kind::Conflict
        }
    }

    fn observed(&self, item: &Observed) -> Option<Change> {
        if item.sha256.as_ref() == Some(&self.sha256) && u64::try_from(self.size) == Ok(item.size) {
            return None;
        }
        let mut change = self.change(self.edit_kind(item));
        change.size = item.size;
        change.sha256 = item.sha256.clone().filter(|_| item.settled());
        Some(change)
    }
}

impl Change {
    fn mark_pending(&mut self) {
        self.kind = Kind::Pending;
        self.sha256 = None;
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
    let hash = if item.settled() { item.sha256 } else { None };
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
    let identities = identity_counts(&tracked, &observed);
    let paths: HashSet<_> = tracked.iter().map(|item| item.path.as_str()).collect();
    let leaves: BTreeMap<_, _> = observed
        .into_iter()
        .map(|item| (item.path.clone(), item))
        .collect();
    let mut changes: Vec<_> = tracked
        .iter()
        .filter_map(|item| item.classify(&leaves))
        .collect();
    changes.extend(
        leaves
            .into_values()
            .filter(|item| !paths.contains(item.path.as_str()))
            .filter_map(|item| untracked(item, models)),
    );
    block_overlaps(&tracked, &mut changes);
    pair_moves(&mut changes, &identities);
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
}

fn block_overlaps(tracked: &[Tracked], changes: &mut [Change]) {
    // A restored file and a new file must never require the same path to be
    // both a directory and a regular file, even on case-insensitive storage.
    let current = tracked
        .iter()
        .filter(|item| item.current)
        .map(|item| (item.path.to_lowercase(), ()))
        .collect();
    for change in changes {
        if blocked(&change.path.to_lowercase(), &current) {
            change.mark_pending();
        }
    }
}

type Counts = HashMap<(String, String), usize>;

fn identity_counts(tracked: &[Tracked], observed: &[Observed]) -> Counts {
    let known = tracked
        .iter()
        .map(|item| identity(&item.path, &item.sha256));
    let found = observed
        .iter()
        .filter_map(|item| Some(identity(&item.path, item.sha256.as_ref()?)));
    let mut counts = Counts::new();
    for key in known.chain(found) {
        *counts.entry(key).or_default() += 1;
    }
    counts
}

fn identity(path: &str, hash: &str) -> (String, String) {
    let name = path.rsplit('/').next().unwrap_or_default();
    (hash.to_owned(), files::extension(name))
}

fn pair_moves(changes: &mut Vec<Change>, counts: &Counts) {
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
