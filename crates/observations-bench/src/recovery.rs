//! Exercise SQLite WAL recovery and ordered input catch-up without a detector or device.

use std::fs::File;
use std::io;
use std::path::Path;
use std::process::{Command, exit};
use std::time::Instant;

use rusqlite::{Connection, OpenFlags, params};
use thiserror::Error;

use crate::graph::ms;
use crate::layout::{Layout, Window};
use crate::report;
use crate::sqlite;
use crate::workload::{HOUR, OUTAGE, RECONNECT, Sample, Workload};

const FILE: &str = "recovery.db";
const BEFORE: i64 = 1;
const UNAVAILABLE: i64 = 2;
const CONNECTED: i64 = 3;
const ABANDONED: i32 = 77;

#[derive(Debug, Error)]
pub(crate) enum Error {
    #[error("recovery SQLite")]
    Sql(#[from] rusqlite::Error),
    #[error("recovery process or files")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Report(#[from] report::Error),
    #[error("crash child did not exit at the interruption point")]
    ChildExit,
    #[error("wrong committed graph or input rows after reopen")]
    WrongCommitted,
    #[error("replayed inputs do not match the ordered outage and reconnect")]
    WrongReplay,
    #[error("expired cursor did not return a gap")]
    NoGap,
    #[error("missing generated power reading")]
    FixtureReading,
    #[error("inputs after cursor {cursor} have expired (first retained: {floor})")]
    Gap { cursor: i64, floor: i64 },
}

struct Recovered {
    received: i64,
    valid: i64,
    missing: usize,
    outage: Sample,
}

pub(crate) fn run(layout: Layout) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let status = Command::new(std::env::current_exe()?)
        .args(["crash-child", layout.name()])
        .current_dir(dir.path())
        .status()?;
    if status.code() != Some(ABANDONED) {
        return Err(Error::ChildExit);
    }
    let start = Instant::now();
    let db = sqlite::connect(&dir.path().join(FILE), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let recovered = read_committed(&db, layout)?;
    let recover = start.elapsed();
    let expired = replay_then_expire(&db, recovered.outage)?;
    report::line(format_args!(
        "sqlite_recovery,{},{:.3},{},{},{},{}",
        layout.name(),
        ms(recover),
        recovered.received,
        recovered.valid,
        recovered.missing,
        expired,
    ))?;
    Ok(())
}

fn read_committed(db: &Connection, layout: Layout) -> Result<Recovered, Error> {
    let end = (RECONNECT / HOUR + 1) * HOUR;
    let chart = sqlite::read(db, layout, Workload::Dryer, Window::Hours6, end)?;
    let outage = power_at(OUTAGE)?;
    let resumed = catch_up(db, BEFORE)?;
    let (received, valid) = chart.iter().fold((0, 0), |(received, valid), row| {
        (received + row.summary.received, valid + row.summary.valid)
    });
    if (received, valid) != (2, 1) || resumed != [(UNAVAILABLE, outage)] {
        return Err(Error::WrongCommitted);
    }
    let missing = resumed
        .iter()
        .filter(|(_, row)| row.value.is_none())
        .count();
    Ok(Recovered {
        received,
        valid,
        missing,
        outage,
    })
}

fn replay_then_expire(db: &Connection, outage: Sample) -> Result<u8, Error> {
    // Delivery resumes from the same cursor; graph removal does not affect the input sequence.
    let reconnect = power_at(RECONNECT)?;
    save_input(db, CONNECTED, reconnect)?;
    db.execute("DELETE FROM graph", [])?;
    if catch_up(db, BEFORE)? != [(UNAVAILABLE, outage), (CONNECTED, reconnect)]
        || !catch_up(db, CONNECTED)?.is_empty()
    {
        return Err(Error::WrongReplay);
    }
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM inputs WHERE seq < ?1", [CONNECTED])?;
    tx.execute("UPDATE retention SET floor = ?1", [CONNECTED])?;
    tx.commit()?;
    let expired = matches!(
        catch_up(db, BEFORE),
        Err(Error::Gap {
            cursor: BEFORE,
            floor: CONNECTED
        })
    );
    if !expired {
        return Err(Error::NoGap);
    }
    Ok(u8::from(expired))
}

pub(crate) fn crash_child(layout: Layout) -> Result<(), Error> {
    let path = Path::new(FILE);
    // This internal command never opens or replaces an existing database.
    File::create_new(path)?;
    let mut db = sqlite::create(path, layout)?;
    create_inputs(&db)?;
    let before = power_at(OUTAGE - 15)?;
    let outage = power_at(OUTAGE)?;
    let reconnect = power_at(RECONNECT)?;
    let tx = db.transaction()?;
    sqlite::insert(&tx, layout, &[before, outage])?;
    save_input(&tx, BEFORE, before)?;
    save_input(&tx, UNAVAILABLE, outage)?;
    tx.commit()?;
    let tx = db.transaction()?;
    sqlite::insert(&tx, layout, &[reconnect])?;
    save_input(&tx, CONNECTED, reconnect)?;
    // No COMMIT, rollback, SQLite close, or Rust destructors.
    exit(ABANDONED)
}

fn create_inputs(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE inputs(seq INTEGER PRIMARY KEY, t INTEGER NOT NULL, value INTEGER);
         CREATE TABLE retention(floor INTEGER NOT NULL);
         INSERT INTO retention VALUES (1);",
    )
}

fn power_at(second: i64) -> Result<Sample, Error> {
    Workload::Dryer
        .samples(second..second + 1)
        .into_iter()
        .find(|row| row.series == 0)
        .ok_or(Error::FixtureReading)
}

fn save_input(db: &Connection, seq: i64, sample: Sample) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO inputs VALUES (?1,?2,?3)",
        params![seq, sample.second, sample.value],
    )?;
    Ok(())
}

fn catch_up(db: &Connection, cursor: i64) -> Result<Vec<(i64, Sample)>, Error> {
    let tx = db.unchecked_transaction()?;
    let floor: i64 = tx.query_row("SELECT floor FROM retention", [], |row| row.get(0))?;
    if cursor + 1 < floor {
        return Err(Error::Gap { cursor, floor });
    }
    let rows = tx
        .prepare_cached("SELECT seq,t,value FROM inputs WHERE seq > ?1 ORDER BY seq")?
        .query_map([cursor], |row| {
            Ok((
                row.get(0)?,
                Sample {
                    second: row.get(1)?,
                    series: 0,
                    value: row.get(2)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    tx.commit()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_rejects_a_missing_committed_chart_even_if_it_can_read_the_input() {
        let dir = tempfile::tempdir().unwrap();
        let db = sqlite::create(&dir.path().join(FILE), Layout::Samples).unwrap();
        create_inputs(&db).unwrap();
        save_input(&db, UNAVAILABLE, power_at(OUTAGE).unwrap()).unwrap();
        assert!(matches!(
            read_committed(&db, Layout::Samples),
            Err(Error::WrongCommitted)
        ));
    }

    #[test]
    fn a_reconnect_cannot_hide_the_missing_ordered_outage() {
        let dir = tempfile::tempdir().unwrap();
        let db = sqlite::create(&dir.path().join(FILE), Layout::Buckets).unwrap();
        create_inputs(&db).unwrap();
        assert!(matches!(
            replay_then_expire(&db, power_at(OUTAGE).unwrap()),
            Err(Error::WrongReplay)
        ));
    }
}
