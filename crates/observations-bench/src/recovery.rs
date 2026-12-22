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
    #[error("crash child did not exit at the interruption point")]
    ChildExit,
    #[error("wrong committed graph or ordered input state after restart")]
    WrongState,
    #[error("inputs after cursor {cursor} have expired (first retained: {floor})")]
    Gap { cursor: i64, floor: i64 },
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
    let end = (RECONNECT / HOUR + 1) * HOUR;
    let chart = sqlite::read(&db, layout, Workload::Dryer, Window::Hours6, end)?;
    let outage = power_at(OUTAGE)?;
    let resumed = catch_up(&db, BEFORE)?;
    let recover = start.elapsed();
    let (got, valid) = chart.iter().fold((0, 0), |(received, valid), row| {
        (received + row.summary.received, valid + row.summary.valid)
    });
    if (got, valid) != (2, 1) || resumed != vec![(UNAVAILABLE, outage)] {
        return Err(Error::WrongState);
    }
    // Delivery resumes from the same cursor; graph removal does not affect the input sequence.
    let reconnect = power_at(RECONNECT)?;
    save_input(&db, CONNECTED, reconnect)?;
    db.execute("DELETE FROM graph", [])?;
    if catch_up(&db, BEFORE)? != [(UNAVAILABLE, outage), (CONNECTED, reconnect)] {
        return Err(Error::WrongState);
    }
    if !catch_up(&db, CONNECTED)?.is_empty() {
        return Err(Error::WrongState);
    }
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM inputs WHERE seq < ?1", [CONNECTED])?;
    tx.execute("UPDATE retention SET floor = ?1", [CONNECTED])?;
    tx.commit()?;
    if !matches!(
        catch_up(&db, BEFORE),
        Err(Error::Gap {
            cursor: BEFORE,
            floor: CONNECTED
        })
    ) {
        return Err(Error::WrongState);
    }
    println!(
        "sqlite_recovery,{},{:.3},2,1,1,1",
        layout.name(),
        ms(recover)
    );
    Ok(())
}

pub(crate) fn crash_child(layout: Layout) -> Result<(), Error> {
    let path = Path::new(FILE);
    // This internal command never opens or replaces an existing database.
    File::create_new(path)?;
    let mut db = sqlite::create(path, layout)?;
    db.execute_batch(
        "CREATE TABLE inputs(seq INTEGER PRIMARY KEY, t INTEGER NOT NULL, value INTEGER);
         CREATE TABLE retention(floor INTEGER NOT NULL);
         INSERT INTO retention VALUES (1);",
    )?;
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

fn power_at(second: i64) -> Result<Sample, Error> {
    Workload::Dryer
        .samples(second..second + 1)
        .into_iter()
        .find(|row| row.series == 0)
        .ok_or(Error::WrongState)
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
