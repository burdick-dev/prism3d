use super::compare::{Change, Kind, Tracked, compare};
use super::*;

fn file(path: &str, hash: &str, current: bool) -> Tracked {
    Tracked {
        path: path.into(),
        kind: "mesh".into(),
        revision_age: 60,
        file_id: Uuid::new_v4(),
        revision_id: Uuid::new_v4(),
        revision_number: 1,
        model_id: None,
        size: 10,
        sha256: hash.into(),
        current,
    }
}

fn found(path: &str, hash: &str) -> Observed {
    Observed {
        path: path.into(),
        size: 10,
        sha256: Some(hash.into()),
        quiet_seconds: 60,
    }
}

fn kinds(changes: &[Change]) -> Vec<Kind> {
    changes.iter().map(|change| change.kind).collect()
}

#[test]
fn a_unique_move_needs_one_source_one_destination_and_the_same_format() {
    let old = file("Models/Clip.STEP", "one", true);
    let id = old.revision_id;
    let new = found("Models/Clamp/hinge.step", "one");
    let changes = compare(vec![old], vec![new], &[]);
    assert_eq!(kinds(&changes), [Kind::Renamed]);
    assert_eq!(changes[0].revision_id, Some(id));
    assert_eq!(
        changes[0].previous_path.as_deref(),
        Some("Models/Clip.STEP")
    );
    assert_eq!(changes[0].path, "Models/Clamp/hinge.step");

    let old = file("Models/a.step", "one", true);
    let new = found("Models/b.stl", "one");
    assert_eq!(
        kinds(&compare(vec![old], vec![new], &[])),
        [Kind::Missing, Kind::New]
    );
}

#[test]
fn duplicates_never_infer_identity_from_hash_or_name() {
    let old = vec![file("a.obj", "x", true), file("b.obj", "x", true)];
    let changes = compare(old, vec![found("c.obj", "x")], &[]);
    assert_eq!(kinds(&changes), [Kind::Missing, Kind::Missing, Kind::New]);
    let new = vec![found("b.obj", "x"), found("c.obj", "x")];
    let changes = compare(vec![file("a.obj", "x", true)], new, &[]);
    assert_eq!(kinds(&changes), [Kind::Missing, Kind::New, Kind::New]);
}

#[test]
fn an_older_copy_is_a_branch_candidate_not_a_current_edit() {
    let older = file("part.step", "one", false);
    let base = older.revision_id;
    let edits = vec![found("part.step", "other"), found("part~r2.step", "two")];
    let tracked = vec![
        older,
        file("part~r2.step", "two", true),
        file("retired.step", "old", false),
    ];
    let changes = compare(tracked, edits, &[]);
    assert_eq!(kinds(&changes), [Kind::Conflict]);
    assert_eq!(changes[0].revision_id, Some(base));
}

#[test]
fn replacing_a_tracked_leaf_with_a_directory_blocks_its_children() {
    let old = file("Models/part.step", "one", true);
    let new = found("Models/part.step/child.step", "two");
    let changes = compare(vec![old], vec![new], &[]);
    assert_eq!(kinds(&changes), [Kind::Pending, Kind::Pending]);
    assert!(changes.iter().all(|change| change.sha256.is_none()));
}

#[test]
fn unstable_bytes_and_blocked_parents_do_not_look_like_deletions() {
    let old = vec![
        file("Models/Part/source.stl", "old", true),
        file("a.obj", "unchanged", true),
    ];
    let blocked = Observed {
        path: "Models/Part".into(),
        size: 0,
        sha256: None,
        quiet_seconds: 0,
    };
    let mut fresh = found("a.obj", "unchanged");
    fresh.quiet_seconds = 0;
    let mut writing = found("b.obj", "new");
    writing.quiet_seconds = 0;
    let changes = compare(old, vec![blocked, fresh, writing], &[]);
    assert_eq!(kinds(&changes), [Kind::Pending, Kind::Pending]);
    assert_eq!(changes[0].path, "Models/Part/source.stl");
    assert!(changes.iter().all(|change| change.sha256.is_none()));
}
