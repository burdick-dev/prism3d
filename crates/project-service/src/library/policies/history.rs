//! Policy is a view of the immutable history, never a filter on downloads.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Presentation, Retention, Rule};

const MINUTE: i64 = 60_000_000;
const DAY: i64 = 1440 * MINUTE;

#[derive(Deserialize, Serialize)]
pub(in crate::library) struct Revision {
    id: Uuid,
    parent_revision_id: Option<Uuid>,
    pinned: bool,
    #[serde(skip_serializing)]
    age_us: i64,
    #[serde(skip_serializing)]
    day: i32,
    #[serde(skip_deserializing)]
    session: Option<usize>,
    #[serde(skip_deserializing)]
    retention: &'static str,
    #[serde(flatten)]
    facts: serde_json::Map<String, serde_json::Value>,
}

impl Revision {
    fn protected(&self, referenced: &HashSet<Uuid>) -> bool {
        self.pinned || self.parent_revision_id.is_none() || referenced.contains(&self.id)
    }
}

impl Rule {
    pub(in crate::library) fn annotate(
        self,
        revisions: &mut [Revision],
        referenced: &HashSet<Uuid>,
    ) {
        if matches!(self.presentation, Presentation::Sessions) {
            self.sessions(revisions);
        }
        let mut parents = HashSet::new();
        let mut buckets = HashSet::new();
        for (offset, revision) in revisions.iter_mut().rev().enumerate() {
            let keep = self.keep(revision, offset, &mut buckets);
            let tip = !parents.contains(&revision.id);
            parents.extend(revision.parent_revision_id);
            let protected = revision.protected(referenced)
                || (tip && !matches!(self.retention, Retention::All));
            revision.retention = retention_label(protected, keep);
        }
    }

    fn keep(self, revision: &Revision, offset: usize, buckets: &mut HashSet<i32>) -> bool {
        match self.retention {
            Retention::All => true,
            Retention::Last => offset < usize::from(self.amount),
            Retention::Days => revision.age_us < i64::from(self.amount) * DAY,
            Retention::Progressive if revision.age_us < DAY => true,
            Retention::Progressive if revision.age_us < 30 * DAY => buckets.insert(revision.day),
            // YYYYMM and YYYYMMDD occupy distinct ranges for actual history.
            Retention::Progressive => buckets.insert(revision.day / 100),
        }
    }

    fn sessions(self, revisions: &mut [Revision]) {
        let mut previous = None;
        let mut start = 1;
        for (index, revision) in revisions.iter_mut().enumerate() {
            if let Some((id, age)) = previous
                && (revision.parent_revision_id != Some(id)
                    || age - revision.age_us >= i64::from(self.minutes) * MINUTE)
            {
                start = index + 1;
            }
            revision.session = Some(start);
            previous = Some((revision.id, revision.age_us));
        }
    }
}

fn retention_label(protected: bool, keep: bool) -> &'static str {
    match (protected, keep) {
        (true, _) => "protected",
        (false, true) => "kept",
        (false, false) => "outside",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(times: &[(i64, i32)]) -> Vec<Revision> {
        let mut parent = None;
        times
            .iter()
            .map(|&(age_us, day)| {
                let id = Uuid::new_v4();
                let revision = Revision {
                    id,
                    parent_revision_id: parent,
                    age_us,
                    day,
                    pinned: false,
                    session: None,
                    retention: "",
                    facts: Default::default(),
                };
                parent = Some(id);
                revision
            })
            .collect()
    }

    #[test]
    fn progressive_keeps_recent_edits_then_daily_and_monthly_checkpoints() {
        let mut revisions = history(&[
            (120 * DAY, 20260101),
            (97 * DAY, 20260201),
            (96 * DAY, 20260202),
            (60 * DAY, 20260310),
            (2 * DAY + MINUTE, 20260507),
            (2 * DAY, 20260507),
            (DAY, 20260508),
            (DAY - 1, 20260508),
            (0, 20260509),
        ]);
        let rule = Rule {
            retention: Retention::Progressive,
            ..Rule::default()
        };
        rule.annotate(&mut revisions, &HashSet::new());
        let states: Vec<_> = revisions.iter().map(|r| r.retention).collect();
        assert_eq!(
            states,
            [
                "protected",
                "outside",
                "kept",
                "kept",
                "outside",
                "kept",
                "kept",
                "kept",
                "protected"
            ]
        );
        assert!(revisions.iter().all(|r| r.session.is_none()));
    }

    #[test]
    fn branches_and_idle_gaps_split_sessions_without_changing_age_retention() {
        let mut revisions = history(&[
            (2 * DAY, 20260101),
            (DAY, 20260102),
            (DAY - MINUTE, 20260102),
            (DAY - MINUTE - 1, 20260102),
            (DAY - 2 * MINUTE, 20260102),
        ]);
        revisions[3].parent_revision_id = Some(revisions[0].id);
        let rule = Rule {
            retention: Retention::Days,
            amount: 1,
            minutes: 1,
            presentation: Presentation::Sessions,
            ..Rule::default()
        };
        rule.annotate(&mut revisions, &HashSet::new());
        let groups: Vec<_> = revisions.iter().map(|r| r.session.unwrap()).collect();
        assert_eq!(groups, [1, 2, 3, 4, 4]);
        assert_eq!(revisions[1].retention, "outside");
        assert_eq!(revisions[2].retention, "protected");
        assert_eq!(revisions[3].retention, "kept");
    }
}
