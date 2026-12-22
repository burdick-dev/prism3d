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
fn idle_replay_reports_both_layouts_with_the_expected_rows_and_ranges() {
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
            ("idle", "buckets-60s", 46_080, 46_080, 5_760)
        ]
    );
    let reads = rows(&out, "sqlite_read");
    for (hours, points) in [(6, 288), (168, 672)] {
        let matching = reads
            .iter()
            .filter(|row| (number(row[3]), number(row[4])) == (hours, points))
            .count();
        assert_eq!(matching, 48);
    }
    assert_eq!(reads.len(), 96);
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
