//! Writer, concurrent range reader and file-size measurements for disposable SQLite.

mod tier;

use std::fs;
use std::io;
use std::ops::Range;
use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::OpenFlags;
use thiserror::Error;

use crate::layout::{Layout, Point, Window};
use crate::report;
use crate::sqlite;
use crate::workload::{DAY, END, HOUR, Workload};

#[derive(Clone, Copy)]
pub(crate) enum Plan {
    Uniform(Layout),
    Tiered,
}

impl Plan {
    pub(crate) const ALL: [Self; 3] = [
        Self::Uniform(Layout::Samples),
        Self::Uniform(Layout::Buckets),
        Self::Tiered,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Uniform(layout) => layout.name(),
            Self::Tiered => "tiered-24h",
        }
    }

    fn incoming(self) -> Layout {
        match self {
            Self::Uniform(layout) => layout,
            Self::Tiered => Layout::Samples,
        }
    }
}

#[derive(Debug, Error)]
pub(crate) enum Error {
    #[error("SQLite graph")]
    Sql(#[from] rusqlite::Error),
    #[error("SQLite graph files")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Report(#[from] report::Error),
    #[error("range reader panicked")]
    ReaderPanic,
    #[error("range reader closed early")]
    ReaderClosed,
    #[error("{0}: graph layouts disagreed on at least one range")]
    DifferentResults(&'static str),
    #[error("{0}: prune deleted the wrong number of rows")]
    WrongPruneCount(&'static str),
    #[error("SQLite checkpoint could not truncate the WAL")]
    CheckpointBusy,
}

#[derive(Clone, Copy, Default)]
struct Disk {
    db: u64,
    wal: u64,
    shm: u64,
}

impl Disk {
    fn measure(dir: &Path) -> io::Result<Self> {
        Ok(Self {
            db: file_size(&dir.join("graph.db"))?,
            wal: file_size(&dir.join("graph.db-wal"))?,
            shm: file_size(&dir.join("graph.db-shm"))?,
        })
    }

    fn total(self) -> u64 {
        self.db + self.wal + self.shm
    }
}

#[derive(Default)]
struct Ingest {
    received: usize,
    stored: usize,
    first_day_rows: usize,
    write: Duration,
    compacted: usize,
    minutes: usize,
    compact: Duration,
    peak_disk: Disk,
    batches: Vec<Range<Instant>>,
}

struct Probe {
    end: i64,
    window: Window,
    elapsed: Range<Instant>,
    points: Vec<Point>,
}

pub(crate) fn run(workload: Workload, plan: Option<Plan>) -> Result<(), Error> {
    if let Some(plan) = plan {
        variant(workload, plan)?;
        return Ok(());
    }
    let [raw, buckets, tiered] = Plan::ALL;
    let samples = variant(workload, raw)?;
    for plan in [buckets, tiered] {
        if samples != variant(workload, plan)? {
            return Err(Error::DifferentResults(workload.name()));
        }
    }
    report::line(format_args!("graph_check,{},equal", workload.name()))?;
    Ok(())
}

fn variant(workload: Workload, layout: Plan) -> Result<Vec<Vec<Point>>, Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("graph.db");
    let mut db = sqlite::create(&path, layout.incoming())?;
    if let Plan::Tiered = layout {
        tier::create(&db)?;
    }
    let (ingest, probes) = thread::scope(|scope| {
        let (send, receive) = sync_channel(0);
        let reader = scope.spawn(|| range_reader(&path, layout, workload, receive));
        let ingest = ingest(&mut db, dir.path(), workload, layout, send);
        let charts = reader.join().map_err(|_panic| Error::ReaderPanic)??;
        Ok::<_, Error>((ingest?, charts))
    })?;
    let before_checkpoint = checkpoint(&db)?;
    let before = Disk::measure(dir.path())?;
    let (removed, elapsed) = prune(&mut db, layout)?;
    if removed != ingest.first_day_rows {
        return Err(Error::WrongPruneCount(workload.name()));
    }
    let after_checkpoint = checkpoint(&db)?;
    let after = Disk::measure(dir.path())?;
    let free: i64 = db.pragma_query_value(None, "freelist_count", |row| row.get(0))?;
    for probe in &probes {
        probe.print(workload, layout, &ingest.batches)?;
    }
    report::line(format_args!(
        "sqlite_maintenance,{},{},{},{},{:.3},{:.3},{:.3}",
        workload.name(),
        layout.name(),
        ingest.compacted,
        ingest.minutes,
        ms(ingest.compact),
        ms(before_checkpoint),
        ms(after_checkpoint)
    ))?;
    let peak = ingest.peak_disk;
    report::line(format_args!(
        "sqlite_write,{},{},{},{},{:.3},{},{},{},{},{},{:.3},{},{},{}",
        workload.name(),
        layout.name(),
        ingest.received,
        ingest.stored,
        ms(ingest.write),
        peak.db,
        peak.wal,
        peak.shm,
        before.db,
        removed,
        ms(elapsed),
        after.db,
        free,
        probes.len() / 2
    ))?;
    Ok(probes.into_iter().map(|probe| probe.points).collect())
}

fn ingest(
    db: &mut rusqlite::Connection,
    dir: &Path,
    workload: Workload,
    layout: Plan,
    reader: SyncSender<i64>,
) -> Result<Ingest, Error> {
    let mut result = Ingest::default();
    for hour in 0..END / HOUR {
        let start = hour * HOUR;
        let rows = workload.samples(start..start + HOUR);
        if start >= Window::Days7.seconds() {
            reader.send(start).map_err(|_unsent| Error::ReaderClosed)?;
        }
        let timer = Instant::now();
        let tx = db.transaction()?;
        let inserted = sqlite::insert(&tx, layout.incoming(), &rows)?;
        // Advance the raw horizon and publish the new hour in the same commit.
        if matches!(layout, Plan::Tiered) && start >= DAY {
            let compact_start = Instant::now();
            let (samples, minutes) = tier::compact(&tx, start - DAY)?;
            result.compact += compact_start.elapsed();
            result.compacted += samples;
            result.minutes += minutes;
            result.stored -= samples - minutes;
            if start - DAY < DAY {
                result.first_day_rows -= samples - minutes;
            }
        }
        tx.commit()?;
        let finish = Instant::now();
        result.write += finish - timer;
        result.batches.push(timer..finish);
        result.received += rows.len();
        result.stored += inserted;
        if start < DAY {
            result.first_day_rows += inserted;
        }
        let disk = Disk::measure(dir)?;
        if disk.total() > result.peak_disk.total() {
            result.peak_disk = disk;
        }
    }
    Ok(result)
}

fn range_reader(
    path: &Path,
    layout: Plan,
    workload: Workload,
    probes: Receiver<i64>,
) -> Result<Vec<Probe>, Error> {
    let db = sqlite::connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut results = Vec::new();
    for (index, end) in probes.into_iter().enumerate() {
        // Rotate first read so the long range is not always warmed by the short one.
        for window in [Window::ALL[index % 2], Window::ALL[(index + 1) % 2]] {
            let start = Instant::now();
            let points = match layout {
                Plan::Uniform(table) => sqlite::read(&db, table, workload, window, end)?,
                Plan::Tiered => sqlite::read_chart(&db, tier::READ, workload, window, end)?,
            };
            results.push(Probe {
                end,
                window,
                elapsed: start..Instant::now(),
                points,
            });
        }
    }
    Ok(results)
}

impl Probe {
    fn print(
        &self,
        workload: Workload,
        layout: Plan,
        writes: &[Range<Instant>],
    ) -> Result<(), report::Error> {
        let overlap = writes
            .iter()
            .any(|write| write.start < self.elapsed.end && self.elapsed.start < write.end);
        report::line(format_args!(
            "sqlite_read,{},{},{},{},{},{:.3},{}",
            workload.name(),
            layout.name(),
            self.end / HOUR,
            self.window.seconds() / HOUR,
            self.points.len(),
            ms(self.elapsed.end - self.elapsed.start),
            u8::from(overlap)
        ))
    }
}

fn prune(db: &mut rusqlite::Connection, layout: Plan) -> rusqlite::Result<(usize, Duration)> {
    let started = Instant::now();
    let mut removed = 0;
    for hour in 0..DAY / HOUR {
        let tx = db.transaction()?;
        let bounds = [hour * HOUR, (hour + 1) * HOUR];
        removed += tx.execute("DELETE FROM graph WHERE t >= ?1 AND t < ?2", bounds)?;
        if let Plan::Tiered = layout {
            removed += tx.execute("DELETE FROM minutes WHERE t >= ?1 AND t < ?2", bounds)?;
        }
        tx.commit()?;
    }
    Ok((removed, started.elapsed()))
}

fn checkpoint(db: &rusqlite::Connection) -> Result<Duration, Error> {
    let started = Instant::now();
    let busy: i32 = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if busy != 0 {
        return Err(Error::CheckpointBusy);
    }
    Ok(started.elapsed())
}

fn file_size(path: &Path) -> io::Result<u64> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.len()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

pub(crate) fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}
