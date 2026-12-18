use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};

use serde_json::Value;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use super::{ApiError, MAX_BYTES, too_large};
use crate::three_mf;

pub(super) struct Archive(ZipWriter<Capped>);

pub(super) struct Written {
    pub(super) path: String,
    pub(super) sha256: String,
}

impl Archive {
    pub(super) fn new() -> Result<Self, ApiError> {
        let file = tempfile::tempfile().map_err(spool_error)?;
        Ok(Self(ZipWriter::new(Capped(file))))
    }

    fn start(&mut self, path: &str) -> Result<(), ApiError> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        self.0.start_file(path, options).map_err(spool_error)
    }

    pub(super) fn add(
        mut self,
        path: String,
        mut file: File,
        size: u64,
    ) -> Result<(Self, Written), ApiError> {
        self.start(&path)?;
        let digest =
            three_mf::copy_and_hash(&mut file, &mut self.0, &path, size).map_err(|error| {
                match error {
                    three_mf::Error::Io(error) => spool_error(error),
                    _ => ApiError::local("verify snapshot spool"),
                }
            })?;
        Ok((
            self,
            Written {
                path,
                sha256: digest.to_string(),
            },
        ))
    }

    pub(super) fn finish(mut self, manifest: Value) -> Result<(File, u64), ApiError> {
        self.start("project.json")?;
        {
            let mut output = BufWriter::new(&mut self.0);
            serde_json::to_writer_pretty(&mut output, &manifest).map_err(spool_error)?;
            output.flush().map_err(spool_error)?;
        }
        let Capped(mut file) = self.0.finish().map_err(spool_error)?;
        let size = file.metadata().map_err(spool_error)?.len();
        file.rewind().map_err(spool_error)?;
        Ok((file, size))
    }
}

fn spool_error(error: impl Into<io::Error>) -> ApiError {
    match error.into().kind() {
        io::ErrorKind::FileTooLarge => too_large(),
        _ => ApiError::local("write snapshot archive"),
    }
}

// ZIP backpatches headers, so limit the highest offset, not bytes written.
struct Capped(File);

impl Seek for Capped {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.0.seek(pos)
    }
}

impl Write for Capped {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > MAX_BYTES.saturating_sub(self.stream_position()?) {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_zip_write_cannot_grow_the_spool_past_512_mib() {
        let mut spool = Capped(tempfile::tempfile().unwrap());
        spool.seek(SeekFrom::Start(512 * 1024 * 1024 - 1)).unwrap();
        let error = spool.write_all(b"end").unwrap_err();
        assert_eq!(
            spool_error(error).0,
            axum::http::StatusCode::PAYLOAD_TOO_LARGE
        );
        assert_eq!(spool.0.metadata().unwrap().len(), 0);
    }
}
