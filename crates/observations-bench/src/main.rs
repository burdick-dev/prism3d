//! Offline benchmark entry point. No service configuration is read.

mod archive;
mod graph;
mod layout;
mod postgres;
mod recovery;
mod report;
mod sqlite;
mod workload;

use std::error::Error as _;
use std::io::{self, BufWriter, Write};
use std::process::ExitCode;

use thiserror::Error;

use layout::Layout;
use workload::Workload;

#[derive(Debug, Error)]
enum Error {
    #[error("usage: observations-bench <sqlite|archive|postgres-sql> [workload]")]
    Usage,
    #[error(transparent)]
    Graph(#[from] graph::Error),
    #[error(transparent)]
    Archive(#[from] archive::Error),
    #[error(transparent)]
    Recovery(#[from] recovery::Error),
    #[error(transparent)]
    Report(#[from] report::Error),
    #[error("emit disposable Postgres replay")]
    Postgres(#[from] std::io::Error),
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Standard error is the last place to say why. If it is closed, the exit code says so.
            let _ = explain(&error, &mut io::stderr().lock());
            ExitCode::FAILURE
        }
    }
}

/// Writes `error` and each of its causes, one to a line.
fn explain(error: &Error, to: &mut impl Write) -> io::Result<()> {
    writeln!(to, "{error}")?;
    let mut cause = error.source();
    while let Some(source) = cause {
        writeln!(to, "  {source}")?;
        cause = source.source();
    }
    Ok(())
}

fn run(args: &[String]) -> Result<(), Error> {
    let (mode, args) = args.split_first().ok_or(Error::Usage)?;
    if let ("crash-child", [name]) = (mode.as_str(), args) {
        let layout = Layout::ALL
            .into_iter()
            .find(|layout| layout.name() == name)
            .ok_or(Error::Usage)?;
        return Ok(recovery::crash_child(layout)?);
    }
    let cases = match args {
        [] => &Workload::ALL[..],
        [name] => Workload::ALL
            .iter()
            .find(|workload| workload.name() == name)
            .map(std::slice::from_ref)
            .ok_or(Error::Usage)?,
        _ => return Err(Error::Usage),
    };
    match mode.as_str() {
        "sqlite" => sqlite(cases)?,
        "archive" => archives(cases)?,
        "postgres-sql" => postgres::emit(&mut BufWriter::new(io::stdout().lock()), cases)?,
        _ => return Err(Error::Usage),
    }
    Ok(())
}

fn sqlite(cases: &[Workload]) -> Result<(), Error> {
    report::line(format_args!("sqlite_version,{}", rusqlite::version()))?;
    report::line(format_args!(
        "columns,sqlite_write,workload,layout,received,stored,write_ms,peak_db_bytes,peak_wal_bytes,peak_shm_bytes,db_bytes_before_prune,removed,prune_ms,db_bytes_after_prune,free_pages,probe_count"
    ))?;
    report::line(format_args!(
        "columns,sqlite_read,workload,layout,end_hour,window_hours,points,elapsed_ms,overlapped_write"
    ))?;
    report::line(format_args!(
        "columns,sqlite_recovery,layout,reopen_and_catch_up_ms,committed_graph_rows,valid_graph_rows,unavailable_after_cursor,expired_cursor_detected"
    ))?;
    for &workload in cases {
        graph::run(workload)?;
    }
    for layout in Layout::ALL {
        recovery::run(layout)?;
    }
    Ok(())
}

fn archives(cases: &[Workload]) -> Result<(), Error> {
    report::line(format_args!(
        "columns,archive,workload,format,chunk_seconds,records,chunks,bytes,encode_and_sync_ms,reopen_select_ms,full_decode_ms,selected_chunks,bytes_read,selected_records,recovered_next_records"
    ))?;
    for &workload in cases {
        archive::run(workload)?;
    }
    Ok(())
}
