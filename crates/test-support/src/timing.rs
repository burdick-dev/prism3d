use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// A span for the CI experiment. Records durations, not database URLs or fixture data.
pub struct Timing(Option<Span>);

struct Span {
    file: PathBuf,
    phase: &'static str,
    start: Instant,
    start_us: u128,
}

impl Timing {
    pub fn start(phase: &'static str) -> Self {
        let Some(file) = std::env::var_os("PRISM3D_TEST_TIMINGS") else {
            return Self(None);
        };
        Self(Some(Span {
            file: file.into(),
            phase,
            start: Instant::now(),
            start_us: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("time since epoch")
                .as_micros(),
        }))
    }
}

impl Drop for Timing {
    fn drop(&mut self) {
        let Some(span) = &self.0 else { return };
        let elapsed = span.start.elapsed().as_micros();
        let exe = std::env::args().next().unwrap_or_default();
        let thread = std::thread::current();
        let test = thread.name().unwrap_or_default();
        let record = format!(
            "{}\t{}\t{elapsed}\t{exe}\t{test}\n",
            span.phase, span.start_us
        );
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&span.file)
            .and_then(|mut file| file.write_all(record.as_bytes()))
            .expect("record CI timing");
    }
}
