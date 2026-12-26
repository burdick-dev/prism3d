use std::fs;
use std::process::{Command, Output};

fn bench() -> Command {
    Command::new(env!("CARGO_BIN_EXE_observations-bench"))
}

fn run(args: &[&str]) -> Output {
    let result = bench().args(args).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

fn rows<'a>(out: &'a str, metric: &str) -> Vec<Vec<&'a str>> {
    out.lines()
        .filter_map(|line| {
            let (tag, fields) = line.split_once(',')?;
            (tag == metric).then(|| fields.split(',').collect())
        })
        .collect()
}

fn number(value: &str) -> u64 {
    value.parse().unwrap()
}

#[test]
fn idle_replay_preserves_sparse_rows_in_all_three_graph_layouts() {
    let out = String::from_utf8(run(&["sqlite", "idle"]).stdout).unwrap();
    let writes = rows(&out, "sqlite_write");
    let counts = writes
        .iter()
        .map(|row| {
            (
                row[0],
                row[1],
                number(row[2]),
                number(row[3]),
                number(row[9]),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        counts,
        [
            ("idle", "samples", 46_080, 46_080, 5_760),
            ("idle", "buckets-60s", 46_080, 46_080, 5_760),
            ("idle", "tiered-24h", 46_080, 46_080, 5_760),
        ]
    );
    let reads = rows(&out, "sqlite_read");
    for (hours, points) in [(6, 288), (168, 672)] {
        let matching = reads
            .iter()
            .filter(|row| (number(row[3]), number(row[4])) == (hours, points))
            .count();
        assert_eq!(matching, 72);
    }
    assert_eq!(reads.len(), 144);
    assert_eq!(rows(&out, "graph_check"), [["idle", "equal"]]);
}

#[test]
fn isolated_tiered_run_folds_only_the_first_eight_hours_of_the_long_print() {
    let out = String::from_utf8(run(&["sqlite", "long-print", "tiered-24h"]).stdout).unwrap();
    let writes = rows(&out, "sqlite_write");
    assert_eq!(writes.len(), 1);
    assert_eq!(
        &writes[0][..4],
        ["long-print", "tiered-24h", "508808", "397448"]
    );
    // Eight channels at two seconds per reading, replaced by one row per minute.
    let maintenance = rows(&out, "sqlite_maintenance");
    assert_eq!(maintenance.len(), 1);
    assert_eq!(
        &maintenance[0][..4],
        ["long-print", "tiered-24h", "115200", "3840"]
    );
    assert_eq!(rows(&out, "sqlite_read").len(), 48);
    assert!(rows(&out, "graph_check").is_empty());
    assert!(rows(&out, "sqlite_recovery").is_empty());
}

#[test]
fn sqlite_reopen_reports_only_committed_inputs_and_the_expired_cursor_for_both_layouts() {
    // Separate subprocess invocation proves WAL reopen with the real child entry point.
    let out = String::from_utf8(run(&["sqlite", "dryer-outage"]).stdout).unwrap();
    let recovery = rows(&out, "sqlite_recovery");
    let resolved = recovery
        .iter()
        .map(|row| {
            (
                row[0],
                [
                    number(row[2]),
                    number(row[3]),
                    number(row[4]),
                    number(row[5]),
                ],
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        resolved,
        [("samples", [2, 1, 1, 1]), ("buckets-60s", [2, 1, 1, 1])]
    );
}

#[test]
fn archive_reports_full_and_selective_record_counts_and_the_recovered_next_file() {
    let out = String::from_utf8(run(&["archive"]).stdout).unwrap();
    let variants = rows(&out, "archive");
    let results = variants
        .iter()
        .map(|row| {
            (
                row[0],
                row[1],
                number(row[2]),
                number(row[3]),
                number(row[11]),
                number(row[12]),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        results,
        [
            ("long-print", "jsonl-gzip", 600, 431_048, 2_400, 2_400),
            ("long-print", "jsonl-gzip", 3600, 431_048, 2_400, 14_400),
            ("long-print", "fixed16-gzip", 600, 431_048, 2_400, 2_400),
            ("long-print", "fixed16-gzip", 3600, 431_048, 2_400, 14_400),
            ("dryer-outage", "jsonl-gzip", 600, 3_538, 10, 80),
            ("dryer-outage", "jsonl-gzip", 3600, 3_538, 10, 480),
            ("dryer-outage", "fixed16-gzip", 600, 3_538, 10, 80),
            ("dryer-outage", "fixed16-gzip", 3600, 3_538, 10, 480),
        ]
    );
}

#[test]
fn only_a_published_manifest_exposes_the_verified_dryer_session_after_writer_exit() {
    let out = String::from_utf8(run(&["archive-recovery", "dryer-outage"]).stdout).unwrap();
    let trials = rows(&out, "archive_recovery");
    assert_eq!(trials.len(), 12);
    for format in ["jsonl-gzip", "fixed16-gzip"] {
        for (seconds, chunks) in [(600, 48), (3600, 8)] {
            let results = trials
                .iter()
                .filter(|row| row[1] == format && number(row[2]) == seconds)
                .map(|row| {
                    assert_eq!(row[0], "dryer-outage");
                    assert_eq!(number(row[4]), chunks);
                    assert_eq!(number(row[5]), 3_538);
                    (row[3], number(row[6]), number(row[7]))
                })
                .collect::<Vec<_>>();
            let [
                (torn, partial_bytes, first),
                (staged, all_bytes, second),
                published,
            ] = results.as_slice()
            else {
                panic!("expected three exit points")
            };
            assert_eq!((*torn, *first), ("torn", 0));
            assert_eq!((*staged, *second), ("staged", 0));
            assert!(partial_bytes < all_bytes);
            assert_eq!(*published, ("published", *all_bytes, 3_538));
        }
    }
}

#[test]
fn archive_child_never_reuses_an_existing_session_directory() {
    let dir = tempfile::tempdir().unwrap();
    let session = dir.path().join("capture");
    fs::create_dir(&session).unwrap();
    let result = bench()
        .args([
            "archive-child",
            "dryer-outage",
            "jsonl-gzip",
            "600",
            "published",
        ])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(fs::read_dir(session).unwrap().count(), 0);
}

#[test]
fn postgres_replay_preserves_nullable_power_in_both_copy_payloads() {
    let out = String::from_utf8(run(&["postgres-sql", "dryer-outage"]).stdout).unwrap();
    let marked = out
        .lines()
        .filter_map(|line| {
            let (series, tail) = line.split_once('\t')?;
            let (time, rest) = tail.split_once('\t')?;
            (series.parse::<u64>().ok()? == 0 && time.parse::<u64>().ok()? == 673_320)
                .then(|| rest.split('\t').collect::<Vec<_>>())
        })
        .collect::<Vec<_>>();
    // Read typed values from the actual COPY payload, not from its SQL text.
    let [raw, bucket] = marked.as_slice() else {
        panic!("one outage in each layout")
    };
    assert_eq!(raw.iter().map(|v| nullable(v)).collect::<Vec<_>>(), [None]);
    assert_eq!(
        bucket.iter().map(|v| nullable(v)).collect::<Vec<_>>(),
        [Some(1), Some(0), Some(0), None, None]
    );
}

fn nullable(field: &str) -> Option<i32> {
    match field {
        "\\N" => None,
        number => Some(number.parse().unwrap()),
    }
}

#[test]
fn invalid_modes_or_workloads_exit_unsuccessfully() {
    for args in [
        &[][..],
        &["unrecognized"],
        &["sqlite", "unknown-workload"],
        &["sqlite", "idle", "fleet"],
        &["archive", "long-print", "tiered-24h"],
        &["crash-child", "unknown-layout"],
    ] {
        let result = bench().args(args).output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(result.stdout, b"");
    }
}

#[test]
fn recovery_child_refuses_to_replace_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recovery.db");
    fs::write(&path, b"keep").unwrap();
    let status = bench()
        .args(["crash-child", "samples"])
        .current_dir(dir.path())
        .output()
        .unwrap()
        .status;
    assert_eq!(status.code(), Some(1));
    assert_eq!(fs::read(&path).unwrap(), b"keep");
}
