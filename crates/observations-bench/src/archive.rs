//! Time-indexed, independently readable gzip files, never a production archive format.

mod codec;
pub(crate) mod publication;

use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::graph::ms;
use crate::report;
use crate::workload::{HOUR, OUTAGE, Sample, Series, Workload};
use codec::Codec;

const TEN_MINUTES: i64 = 600;
const FORMATS: [Codec; 2] = [Codec::JsonLines, Codec::FixedLe];
const WIDTHS: [i64; 2] = [TEN_MINUTES, HOUR];
const INDEX: &str = "index.json";

#[derive(Debug, Error)]
pub(crate) enum Error {
    #[error("archive files")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Report(#[from] report::Error),
    #[error("archive manifest")]
    Manifest(#[from] serde_json::Error),
    #[error("archive frame")]
    Codec(#[from] codec::Error),
    #[error("readback of {0} differed from source")]
    DifferentReadback(&'static str),
    #[error("fixture must contain at least two adjacent chunks")]
    FixtureSize,
    #[error("truncated chunk was accepted or rejected for the wrong reason")]
    Truncation,
    #[error("invalid archive writer trial")]
    Trial,
    #[error("archive writer did not exit at the interruption point")]
    ChildExit,
    #[error("unexpected manifest state after writer exit")]
    Publication,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: Codec,
    range: Range<i64>,
    series: Vec<Series>,
    chunks: Vec<Chunk>,
}

#[derive(Serialize, Deserialize)]
struct Chunk {
    range: Range<i64>,
    bytes: u64,
}

impl Manifest {
    fn select(&self, dir: &Path, range: Range<i64>) -> Result<(u64, usize, Vec<Sample>), Error> {
        let mut bytes = 0;
        let mut chunks = 0;
        let mut rows = Vec::new();
        for (index, chunk) in self.chunks.iter().enumerate() {
            if chunk.range.start < range.end && range.start < chunk.range.end {
                bytes += chunk.bytes;
                chunks += 1;
                rows.extend(
                    self.format
                        .read(&chunk_path(dir, index))?
                        .into_iter()
                        .filter(|row| range.contains(&row.second)),
                );
            }
        }
        Ok((bytes, chunks, rows))
    }
}

pub(crate) fn run(workload: Workload) -> Result<(), Error> {
    let Some(session) = workload.session() else {
        return Ok(());
    };
    let source = workload.samples(session.clone());
    for codec in FORMATS {
        for width in WIDTHS {
            variant(workload, session.clone(), &source, codec, width)?;
        }
    }
    Ok(())
}

fn variant(
    workload: Workload,
    session: Range<i64>,
    source: &[Sample],
    format: Codec,
    width: i64,
) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(INDEX);
    let timer = Instant::now();
    let manifest = write_chunks(dir.path(), workload, session, source, format, width)?;
    let manifest_bytes = write_manifest(&path, &serde_json::to_vec(&manifest)?)?;
    let write = timer.elapsed();

    let start = match workload {
        // Include the outage edge in the selective query.
        Workload::Dryer => OUTAGE - 60,
        Workload::Idle | Workload::LongPrint | Workload::Fleet => manifest.range.start + 123,
    };
    let range = start..start + TEN_MINUTES;
    let timer = Instant::now();
    let reopened: Manifest = serde_json::from_reader(BufReader::new(File::open(&path)?))?;
    let (select_bytes, files, selected) = reopened.select(dir.path(), range.clone())?;
    let select = timer.elapsed();
    if selected != cut(source, range) || reopened.series != workload.series() {
        return Err(Error::DifferentReadback("selective read or metadata"));
    }
    let timer = Instant::now();
    let (frame_bytes, _, full) = reopened.select(dir.path(), manifest.range.clone())?;
    let decode = timer.elapsed();
    if full != source {
        return Err(Error::DifferentReadback("full session"));
    }
    let recovered = interrupt(dir.path(), &reopened, source)?;
    report::line(format_args!(
        "archive,{},{},{},{},{},{},{:.3},{:.3},{:.3},{},{},{},{}",
        workload.name(),
        format.name(),
        width,
        source.len(),
        manifest.chunks.len(),
        frame_bytes + manifest_bytes,
        ms(write),
        ms(select),
        ms(decode),
        files,
        select_bytes + manifest_bytes,
        selected.len(),
        recovered
    ))?;
    Ok(())
}

fn write_chunks(
    dir: &Path,
    workload: Workload,
    range: Range<i64>,
    source: &[Sample],
    format: Codec,
    width: i64,
) -> Result<Manifest, Error> {
    build_index(workload, range, format, width, |index, interval| {
        Ok(format.write(&chunk_path(dir, index), cut(source, interval))?)
    })
}

fn build_index(
    workload: Workload,
    range: Range<i64>,
    format: Codec,
    width: i64,
    mut chunk_bytes: impl FnMut(usize, Range<i64>) -> Result<u64, Error>,
) -> Result<Manifest, Error> {
    let mut chunks = Vec::new();
    let mut start = range.start;
    while start < range.end {
        let interval = start..(start + width).min(range.end);
        let bytes = chunk_bytes(chunks.len(), interval.clone())?;
        start = interval.end;
        chunks.push(Chunk {
            range: interval,
            bytes,
        });
    }
    Ok(Manifest {
        format,
        range,
        series: workload.series(),
        chunks,
    })
}

fn write_manifest(path: &Path, bytes: &[u8]) -> Result<u64, Error> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}

fn interrupt(dir: &Path, manifest: &Manifest, source: &[Sample]) -> Result<usize, Error> {
    let middle = manifest.chunks.len() / 2;
    let torn = manifest.chunks.get(middle).ok_or(Error::FixtureSize)?;
    let next = manifest.chunks.get(middle + 1).ok_or(Error::FixtureSize)?;
    OpenOptions::new()
        .write(true)
        .open(chunk_path(dir, middle))?
        .set_len(torn.bytes / 2)?;
    if !matches!(
        manifest.select(dir, torn.range.clone()),
        Err(Error::Codec(codec::Error::Io(_)))
    ) {
        return Err(Error::Truncation);
    }
    let (_, _, recovered) = manifest.select(dir, next.range.clone())?;
    if recovered != cut(source, next.range.clone()) || recovered.is_empty() {
        return Err(Error::DifferentReadback("chunk after truncated chunk"));
    }
    Ok(recovered.len())
}

fn cut(source: &[Sample], range: Range<i64>) -> &[Sample] {
    let start = source.partition_point(|row| row.second < range.start);
    let end = source.partition_point(|row| row.second < range.end);
    &source[start..end]
}

fn chunk_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("{index}.gz"))
}
