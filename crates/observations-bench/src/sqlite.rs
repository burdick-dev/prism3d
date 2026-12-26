//! Only disposable SQLite files and their graph tables are opened here.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, Transaction, named_params, params};

use crate::layout::{Layout, Point, Summary, Window, buckets};
use crate::workload::{Sample, Workload};

pub(crate) fn connect(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA cache_size=-8192; PRAGMA temp_store=MEMORY;")?;
    Ok(db)
}

pub(crate) fn create(path: &Path, layout: Layout) -> rusqlite::Result<Connection> {
    let db = connect(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    // Only fixed layout DDL enters the SQL string, not data or arguments.
    db.execute_batch(&format!(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA wal_autocheckpoint=1000;
         CREATE TABLE graph ({}) WITHOUT ROWID;
         CREATE INDEX graph_time ON graph(t);",
        layout.columns()
    ))?;
    Ok(db)
}

pub(crate) fn insert(
    tx: &Transaction<'_>,
    layout: Layout,
    rows: &[Sample],
) -> rusqlite::Result<usize> {
    match layout {
        Layout::Samples => {
            let mut statement = tx.prepare_cached("INSERT INTO graph VALUES (?1,?2,?3)")?;
            for sample in rows {
                statement.execute(params![sample.series, sample.second, sample.value])?;
            }
            Ok(rows.len())
        }
        Layout::Buckets => {
            let mut statement =
                tx.prepare_cached("INSERT INTO graph VALUES (?1,?2,?3,?4,?5,?6,?7)")?;
            let rows = buckets(rows);
            for (&(second, series), summary) in &rows {
                statement.execute(params![
                    series,
                    second,
                    summary.received,
                    summary.valid,
                    summary.sum,
                    summary.min,
                    summary.max
                ])?;
            }
            Ok(rows.len())
        }
    }
}

pub(crate) fn read(
    db: &Connection,
    layout: Layout,
    workload: Workload,
    window: Window,
    end: i64,
) -> rusqlite::Result<Vec<Point>> {
    read_chart(db, layout.read_sql(), workload, window, end)
}

pub(crate) fn read_chart(
    db: &Connection,
    query: &'static str,
    workload: Workload,
    window: Window,
    end: i64,
) -> rusqlite::Result<Vec<Point>> {
    let range = window.range(end);
    db.prepare_cached(query)?
        .query_map(
            // SQLite treats `$N` as names, not PostgreSQL's parameter positions.
            named_params! {
                "$1": window.resolution(),
                "$2": workload.first_device_series(),
                "$3": range.start,
                "$4": range.end,
            },
            |row| {
                Ok(Point {
                    series: row.get(0)?,
                    bin: row.get(1)?,
                    summary: Summary {
                        received: row.get(2)?,
                        valid: row.get(3)?,
                        sum: row.get(4)?,
                        min: row.get(5)?,
                        max: row.get(6)?,
                    },
                })
            },
        )?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_retains_real_zero_and_extrema_but_does_not_fill_unavailable_or_absent_values() {
        let dir = tempfile::tempdir().unwrap();
        let rows = [
            Sample {
                second: 0,
                series: 0,
                value: Some(0),
            },
            Sample {
                second: 15,
                series: 0,
                value: None,
            },
            Sample {
                second: 63,
                series: 0,
                value: Some(100),
            },
            Sample {
                second: 84,
                series: 0,
                value: Some(8),
            },
            Sample {
                second: 600,
                series: 0,
                value: None,
            },
        ];
        let expected = [
            Point {
                series: 0,
                bin: 0,
                summary: Summary {
                    received: 4,
                    valid: 3,
                    sum: 108,
                    min: Some(0),
                    max: Some(100),
                },
            },
            Point {
                series: 0,
                bin: 2,
                summary: Summary {
                    received: 1,
                    ..Summary::default()
                },
            },
        ];
        for layout in [Layout::Samples, Layout::Buckets] {
            let mut db = create(&dir.path().join(layout.name()), layout).unwrap();
            let tx = db.transaction().unwrap();
            insert(&tx, layout, &rows).unwrap();
            tx.commit().unwrap();
            assert_eq!(
                read(&db, layout, Workload::Dryer, Window::Hours6, 21_600).unwrap(),
                expected
            );
        }
    }
}
