//! The browser schedules scans, never decides whether a file is due.
//! Only current, settled edits can be accepted without a human decision.
use super::{
    ApiError, Apply, Kind, Model, Observed, Scan, Tracked, Working, compare, policies, stale,
};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize)]
pub(super) struct Plan {
    revision: String,
    paths: Vec<Due>,
}

#[derive(Serialize)]
#[serde(transparent)]
struct Due {
    path: String,
    #[serde(skip)]
    quiet: u64,
}

impl Scan {
    pub(super) fn plan(
        work: &Working,
        tracked: Vec<Tracked>,
        observed: Vec<Observed>,
        models: &[Model],
        rules: policies::Layers,
    ) -> Self {
        let automatic = tracked
            .iter()
            .any(|file| file.current && rules.rule(&file.kind).automatic());
        let due = automatic.then(|| due_paths(&tracked, &observed, &rules));
        let changes = compare::compare(tracked, observed, models);
        let capture = due.map(|due| Plan {
            revision: rules.revision(),
            paths: changes
                .iter()
                .filter(|change| change.kind == Kind::Modified)
                .filter_map(|change| {
                    Some(Due {
                        quiet: *due.get(&change.path)?,
                        path: change.path.clone(),
                    })
                })
                .collect(),
        });
        Self {
            generation: work.generation,
            location_revision: work.location_revision,
            changes,
            capture,
        }
    }

    pub(super) fn validate(&self, request: &Apply) -> Result<u64, ApiError> {
        if !self.changes.contains(&request.change) {
            return Err(stale());
        }
        if request.model_id.is_some() && request.change.kind != Kind::New {
            return Err(ApiError::invalid(
                "Only new files can be assigned during review.",
            ));
        }
        let Some(version) = &request.automatic else {
            return Ok(0);
        };
        self.capture
            .as_ref()
            .filter(|plan| plan.revision == *version)
            .and_then(|plan| {
                plan.paths
                    .iter()
                    .find(|due| due.path == request.change.path)
            })
            .map(|due| due.quiet)
            .ok_or_else(stale)
    }
}

fn due_paths(
    tracked: &[Tracked],
    observed: &[Observed],
    rules: &policies::Layers,
) -> HashMap<String, u64> {
    let ages: HashMap<_, _> = observed
        .iter()
        .map(|item| (&item.path, item.quiet_seconds))
        .collect();
    tracked
        .iter()
        .filter(|file| file.current)
        .filter_map(|file| {
            let age = *ages.get(&file.path)?;
            let quiet = rules.rule(&file.kind).due(age, file.revision_age)?;
            Some((file.path.clone(), quiet))
        })
        .collect()
}
