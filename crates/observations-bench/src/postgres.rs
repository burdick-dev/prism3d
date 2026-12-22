//! Emit a psql replay for an empty, disposable, network-disabled Postgres.
//! The emitter makes no connection and accepts no database URL.

use std::io::{self, Write};

use crate::layout::{Layout, Window, buckets};
use crate::workload::{DAY, END, HOUR, Workload};

pub(crate) fn emit(out: &mut impl Write, cases: &[Workload]) -> io::Result<()> {
    writeln!(
        out,
        "\\set ON_ERROR_STOP on
         \\set QUIET on
         SELECT 'pg_version', version(), current_setting('synchronous_commit'),
                current_setting('fsync'), current_setting('autovacuum');
         SELECT 'columns', 'pg_state', 'workload', 'layout', 'phase', 'rows',
                'elapsed_ms', 'relation_bytes', 'wal_insert_bytes';
         SELECT 'columns', 'pg_read', 'workload', 'layout', 'window_hours', 'points', 'elapsed_ms';"
    )?;
    for &workload in cases {
        for layout in Layout::ALL {
            variant(out, workload, layout)?;
        }
        writeln!(
            out,
            "DO $$ BEGIN
                IF EXISTS (TABLE samples_6 EXCEPT TABLE buckets_6)
                   OR EXISTS (TABLE buckets_6 EXCEPT TABLE samples_6)
                   OR EXISTS (TABLE samples_168 EXCEPT TABLE buckets_168)
                   OR EXISTS (TABLE buckets_168 EXCEPT TABLE samples_168)
                THEN RAISE EXCEPTION 'chart layouts disagree';
                END IF;
             END $$;
             DROP TABLE samples_6, buckets_6, samples_168, buckets_168;
             SELECT 'pg_check', '{}', 'equal';",
            workload.name()
        )?;
    }
    out.flush()
}

fn variant(out: &mut impl Write, workload: Workload, layout: Layout) -> io::Result<()> {
    writeln!(
        out,
        "\\set workload {}
         \\set layout {}
         CREATE TABLE graph ({});
         CREATE INDEX graph_time ON graph(t);
         PREPARE chart(bigint, integer, bigint, bigint) AS {};
         PREPARE prune(bigint, bigint) AS DELETE FROM graph WHERE t >= $1 AND t < $2;",
        workload.name(),
        layout.name(),
        layout.columns(),
        layout.read_sql()
    )?;
    mark(out)?;
    let (stored, expired) = copy_hours(out, workload, layout)?;
    state(out, "copy", stored)?;
    read_charts(out, workload, layout)?;
    mark(out)?;
    for hour in 0..DAY / HOUR {
        writeln!(
            out,
            "EXECUTE prune({}, {});",
            hour * HOUR,
            (hour + 1) * HOUR
        )?;
    }
    state(out, "prune", expired)?;
    writeln!(
        out,
        "DO $$ BEGIN
            IF (SELECT count(*) FROM graph) <> {remaining}
               OR EXISTS (SELECT 1 FROM graph WHERE t < {DAY})
            THEN RAISE EXCEPTION 'pruned wrong coverage';
            END IF;
         END $$;
         DEALLOCATE chart;
         DEALLOCATE prune;
         DROP TABLE graph;",
        remaining = stored - expired
    )
}

fn copy_hours(
    out: &mut impl Write,
    workload: Workload,
    layout: Layout,
) -> io::Result<(usize, usize)> {
    let (mut stored, mut expired) = (0, 0);
    for hour in 0..END / HOUR {
        let start = hour * HOUR;
        let samples = workload.samples(start..start + HOUR);
        writeln!(out, "COPY graph FROM STDIN;")?;
        let count = match layout {
            Layout::Samples => {
                for row in &samples {
                    writeln!(out, "{}\t{}\t{}", row.series, row.second, field(row.value))?;
                }
                samples.len()
            }
            Layout::Buckets => {
                let rows = buckets(&samples);
                for (&(second, series), summary) in &rows {
                    writeln!(
                        out,
                        "{series}\t{second}\t{}\t{}\t{}\t{}\t{}",
                        summary.received,
                        summary.valid,
                        summary.sum,
                        field(summary.min),
                        field(summary.max)
                    )?;
                }
                rows.len()
            }
        };
        writeln!(out, "\\.")?;
        stored += count;
        if start < DAY {
            expired += count;
        }
    }
    Ok((stored, expired))
}

fn field(value: Option<i32>) -> String {
    value.map_or_else(|| "\\N".into(), |number| number.to_string())
}

fn mark(out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "SELECT clock_timestamp() AS mark, pg_current_wal_insert_lsn() AS lsn \\gset"
    )
}

fn state(out: &mut impl Write, phase: &'static str, rows: usize) -> io::Result<()> {
    writeln!(
        out,
        "SELECT 'pg_state', :'workload', :'layout', '{phase}', {rows},
                round(extract(epoch FROM clock_timestamp() - :'mark'::timestamptz) * 1000, 3),
                pg_total_relation_size('graph'), pg_wal_lsn_diff(pg_current_wal_insert_lsn(), :'lsn');"
    )
}

fn read_charts(out: &mut impl Write, workload: Workload, layout: Layout) -> io::Result<()> {
    let prefix = match layout {
        Layout::Samples => "samples",
        Layout::Buckets => "buckets",
    };
    for window in Window::ALL {
        let hours = window.seconds() / HOUR;
        let range = window.range(END);
        mark(out)?;
        writeln!(
            out,
            "CREATE TEMP TABLE {prefix}_{hours} AS EXECUTE chart({}, {}, {}, {});
             SELECT clock_timestamp() AS finished \\gset
             SELECT 'pg_read', :'workload', :'layout', {hours},
                    (SELECT count(*) FROM {prefix}_{hours}),
                    round(extract(epoch FROM :'finished'::timestamptz - :'mark'::timestamptz) * 1000, 3);",
            window.resolution(), workload.first_device_series(), range.start, range.end
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct OutputLimit(usize);

    impl Write for OutputLimit {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.0 == 0 {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let written = bytes.len().min(self.0);
            self.0 -= written;
            Ok(written)
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::StorageFull.into())
        }
    }

    #[test]
    fn closing_the_output_before_replay_is_an_io_error() {
        let error = emit(&mut OutputLimit(0), &[Workload::Idle]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn closing_the_output_at_layout_setup_cannot_report_that_variant_as_written() {
        let error = variant(&mut OutputLimit(0), Workload::Idle, Layout::Buckets).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn output_loss_inside_a_bucket_copy_cannot_report_ingested_rows() {
        let error = copy_hours(&mut OutputLimit(24), Workload::Idle, Layout::Buckets).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }

    #[test]
    fn the_replay_is_not_complete_if_the_output_cannot_be_flushed() {
        let error = emit(&mut OutputLimit(usize::MAX), &[Workload::Dryer]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    }
}
