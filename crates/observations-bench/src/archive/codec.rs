//! Two lossless record encodings using the same gzip compressor.

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::workload::Sample;

// One hour contains 14,400 records even for the busiest archived print.
const MAX_FRAME_BYTES: u64 = 4 * 1024 * 1024;
const RECORD_BYTES: usize = 16;
const UNAVAILABLE: i32 = i32::MIN;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(super) enum Codec {
    JsonLines,
    FixedLe,
}

#[derive(Debug, Error)]
pub(crate) enum Error {
    #[error("read or write gzip chunk")]
    Io(#[from] io::Error),
    #[error("encode or decode JSON record")]
    Json(#[from] serde_json::Error),
    #[error("truncated fixed-width record")]
    RecordLength(#[from] std::array::TryFromSliceError),
    #[error("observed value collides with the archive's unavailable marker")]
    ReservedValue,
    #[error("gzip frame exceeded the decoded size limit")]
    FrameTooLarge,
}

impl Codec {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::JsonLines => "jsonl-gzip",
            Self::FixedLe => "fixed16-gzip",
        }
    }

    pub(super) fn write(self, path: &Path, rows: &[Sample]) -> Result<u64, Error> {
        let mut records = BufWriter::new(GzEncoder::new(Vec::new(), Compression::new(6)));
        for &row in rows {
            match self {
                Self::JsonLines => {
                    serde_json::to_writer(&mut records, &row)?;
                    records.write_all(b"\n")?;
                }
                Self::FixedLe => records.write_all(&fixed_bytes(row)?)?,
            }
        }
        let bytes = records.into_inner().map_err(|e| e.into_error())?.finish()?;
        let mut file = File::create_new(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(file.metadata()?.len())
    }

    pub(super) fn read(self, path: &Path) -> Result<Vec<Sample>, Error> {
        let mut bytes = Vec::new();
        GzDecoder::new(File::open(path)?)
            .take(MAX_FRAME_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if u64::try_from(bytes.len()).expect("frame is limited to 4 MiB") > MAX_FRAME_BYTES {
            return Err(Error::FrameTooLarge);
        }
        match self {
            Self::JsonLines => Ok(serde_json::Deserializer::from_slice(&bytes)
                .into_iter::<Sample>()
                .collect::<Result<_, _>>()?),
            Self::FixedLe => bytes.chunks(RECORD_BYTES).map(fixed_record).collect(),
        }
    }
}

fn fixed_bytes(row: Sample) -> Result<[u8; RECORD_BYTES], Error> {
    if row.value == Some(UNAVAILABLE) {
        return Err(Error::ReservedValue);
    }
    let mut record = [0; RECORD_BYTES];
    record[..8].copy_from_slice(&row.second.to_le_bytes());
    record[8..12].copy_from_slice(&row.series.to_le_bytes());
    record[12..].copy_from_slice(&row.value.unwrap_or(UNAVAILABLE).to_le_bytes());
    Ok(record)
}

fn fixed_record(bytes: &[u8]) -> Result<Sample, Error> {
    let record: &[u8; RECORD_BYTES] = bytes.try_into()?;
    let second = i64::from_le_bytes(record[..8].try_into()?);
    let series = u32::from_le_bytes(record[8..12].try_into()?);
    let value = i32::from_le_bytes(record[12..].try_into()?);
    Ok(Sample {
        second,
        series,
        value: (value != UNAVAILABLE).then_some(value),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_encodings_keep_signed_values_zero_and_unavailable_distinct() {
        let fixtures = [
            Sample {
                second: 17,
                series: 3,
                value: Some(-340),
            },
            Sample {
                second: 80,
                series: 3,
                value: Some(0),
            },
            Sample {
                second: 100,
                series: 4,
                value: None,
            },
        ];
        let dir = tempfile::tempdir().unwrap();
        for format in [Codec::JsonLines, Codec::FixedLe] {
            let path = dir.path().join(format.name());
            format.write(&path, &fixtures).unwrap();
            assert_eq!(format.read(&path).unwrap(), fixtures);
        }
    }

    #[test]
    fn truncated_gzip_trailer_is_refused_even_if_record_payload_is_complete() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chunk");
        let len = Codec::FixedLe
            .write(
                &path,
                &[Sample {
                    second: 17,
                    series: 3,
                    value: Some(-340),
                }],
            )
            .unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(len - 1)
            .unwrap();
        assert!(matches!(Codec::FixedLe.read(&path), Err(Error::Io(_))));
    }
}
