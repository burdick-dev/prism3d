//! One private workspace per movie. The caller owns the future, the children
//! and the workspace together; cancelling a render leaves no worker behind.

use std::process::Stdio;
use std::time::Duration;

use prism3d_contracts::storage::objects_v1::StorageError;
use tempfile::TempDir;
use tokio::fs;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

use super::MAX_VIDEO;
use super::edits::{MAX_MUSIC, music_format};
use super::media::ClipReader;
use crate::numbers;

mod ffmpeg;
#[cfg(test)]
mod tests;

const MAX_SECONDS: f64 = 86_400.0;
/// The most layer frames a job may send: 24 for each of `MAX_SECONDS`.
const MAX_FRAMES: usize = 24 * 86_400;
const FAILED: &str = "Could not process the timelapse.";
pub(super) const INVALID: &str = "The timelapse video is invalid or unsupported.";
const INVALID_EDIT: &str = "Check the trim, playback speed and volume.";
const INVALID_MUSIC: &str = "Choose an MP3 or WAV file up to 16 MiB.";
const TOO_LARGE: &str = "The timelapse exceeds 128 MiB.";

pub(super) enum Source {
    Layers {
        frames: mpsc::Receiver<Vec<u8>>,
        rotation: i16,
    },
    Native(Vec<u8>),
    Saved(ClipReader),
}

pub(super) struct Edit {
    pub start: f64,
    pub end: f64,
    pub speed: f64,
    pub music: Option<Vec<u8>>,
    pub volume: i32,
}

pub(super) struct Movie {
    pub bytes: Vec<u8>,
    pub duration: f64,
}

pub(super) async fn encode(
    source: Source,
    edit: Option<Edit>,
    progress: watch::Sender<u8>,
) -> Result<Movie, &'static str> {
    let job = Job {
        dir: workspace()?,
        progress,
        tool: |name| Command::new(name),
    };
    timeout(Duration::from_secs(600), job.render(source, edit))
        .await
        .or(Err("Processing the timelapse took too long."))?
}

/// Logs why a tool or the workspace failed, for whoever runs the service. The person who asked
/// for the timelapse is told only that it failed.
fn failed(error: std::io::Error) -> &'static str {
    tracing::warn!(%error, "timelapse processing failed");
    FAILED
}

pub(super) fn read_failed(reason: StorageError) -> &'static str {
    tracing::warn!(%reason, "cannot read retained timelapse for editing");
    FAILED
}

fn workspace() -> Result<TempDir, &'static str> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder.tempdir().map_err(failed)
}

struct Job {
    dir: TempDir,
    progress: watch::Sender<u8>,
    tool: fn(&str) -> Command,
}

impl Job {
    fn command(&self, name: &str) -> Command {
        let mut command = (self.tool)(name);
        command
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .current_dir(self.dir.path())
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .args(["-loglevel", "error", "-max_alloc", "67108864"]);
        command
    }

    async fn render(&self, source: Source, edit: Option<Edit>) -> Result<Movie, &'static str> {
        let mut command = self.command("ffmpeg");
        command.args(["-nostdin", "-xerror", "-abort_on", "empty_output_stream"]);
        command.args(["-filter_threads", "1", "-nostats", "-progress", "pipe:1"]);
        let (frames, seconds) = match (source, edit) {
            (Source::Layers { frames, rotation }, None) => {
                advance(&self.progress, 1);
                ffmpeg::layers(&mut command, rotation)?;
                (Some(frames), None)
            }
            (Source::Native(bytes), None) => {
                advance(&self.progress, 1);
                let format = ffmpeg::video(&bytes)?;
                let duration = self.video(bytes, format).await?;
                ffmpeg::native(&mut command, format);
                (None, Some(duration))
            }
            (Source::Saved(reader), Some(edit)) => {
                let duration = self.saved(reader).await?;
                let seconds = self.edit(&mut command, edit, duration).await?;
                (None, Some(seconds))
            }
            _ => return Err(INVALID_EDIT),
        };
        ffmpeg::output(&mut command);
        advance(&self.progress, 5);
        let mut child = command.spawn().map_err(failed)?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("piped stdout");
        tokio::try_join!(
            feed(stdin, frames),
            track(stdout, seconds, &self.progress),
            async {
                let status = child.wait().await.map_err(failed)?;
                status.success().then_some(()).ok_or(FAILED)
            },
        )?;
        advance(&self.progress, 95);
        let path = self.dir.path().join("movie.mp4");
        // -fs can stop successfully just past its limit. Never publish that prefix.
        if fs::metadata(&path).await.map_err(failed)?.len() > MAX_VIDEO as u64 {
            return Err(TOO_LARGE);
        }
        let duration = self.probe("movie.mp4", "mov").await?;
        let bytes = fs::read(path).await.map_err(failed)?;
        advance(&self.progress, 100);
        Ok(Movie { bytes, duration })
    }

    /// The probe must see the complete selected revision, never a prefix.
    async fn saved(&self, mut reader: ClipReader) -> Result<f64, &'static str> {
        let mut chunk = reader.next().await.map_err(read_failed)?.ok_or(INVALID)?;
        if ffmpeg::video(&chunk)? != "mov" {
            return Err(INVALID_EDIT);
        }
        advance(&self.progress, 1);
        let mut file = fs::File::create(self.dir.path().join("video"))
            .await
            .map_err(failed)?;
        loop {
            file.write_all(&chunk).await.map_err(failed)?;
            let Some(next) = reader.next().await.map_err(read_failed)? else {
                break;
            };
            chunk = next;
        }
        drop(reader);
        file.flush().await.map_err(failed)?;
        drop(file);
        self.probe("video", "mov").await
    }

    async fn video(&self, bytes: Vec<u8>, format: &str) -> Result<f64, &'static str> {
        if bytes.len() > MAX_VIDEO {
            return Err(TOO_LARGE);
        }
        self.write("video", bytes).await?;
        self.probe("video", format).await
    }

    async fn write(&self, name: &str, bytes: Vec<u8>) -> Result<(), &'static str> {
        // File::write_all streams bounded chunks instead of cloning an entire movie.
        let mut file = fs::File::create(self.dir.path().join(name))
            .await
            .map_err(failed)?;
        file.write_all(&bytes).await.map_err(failed)?;
        file.flush().await.map_err(failed)
    }

    async fn probe(&self, name: &str, format: &str) -> Result<f64, &'static str> {
        let mut probe = self.command("ffprobe");
        probe.args([
            "-select_streams",
            "V:0",
            "-show_entries",
            "stream=codec_type:format=duration",
        ]);
        probe.args(["-of", "default=nw=1:nk=1"]);
        ffmpeg::input(&mut probe, format, name);
        // Only two scalar fields. Command::output would also buffer stderr,
        // including any diagnostics generated by corrupt input.
        let child = probe.spawn().map_err(failed)?;
        let output = child.wait_with_output().await.map_err(failed)?;
        let mut fields = std::str::from_utf8(&output.stdout)
            .map_err(|_not_utf8| INVALID)?
            .lines();
        if !output.status.success() || fields.next() != Some("video") {
            return Err(INVALID);
        }
        fields
            .next()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|&duration| duration > 0.0 && duration <= MAX_SECONDS)
            .ok_or(INVALID)
    }

    async fn edit(
        &self,
        command: &mut Command,
        mut edit: Edit,
        duration: f64,
    ) -> Result<f64, &'static str> {
        let seconds = (edit.end - edit.start) / edit.speed;
        if !(0.0..edit.end).contains(&edit.start)
            || edit.end > duration
            || !matches!(edit.speed, 0.5 | 1.0 | 1.5 | 2.0 | 4.0)
            || seconds > MAX_SECONDS
            || !(0..=100).contains(&edit.volume)
        {
            return Err(INVALID_EDIT);
        }
        let music = if let Some(bytes) = edit.music.take() {
            if bytes.len() > MAX_MUSIC {
                return Err(INVALID_MUSIC);
            }
            let Some(format @ ("mp3" | "wav")) = music_format(&bytes) else {
                return Err(INVALID_MUSIC);
            };
            self.write("music", bytes).await?;
            Some(format)
        } else {
            None
        };
        ffmpeg::edit(command, &edit, music, seconds);
        Ok(seconds)
    }
}

async fn feed(
    stdin: Option<ChildStdin>,
    frames: Option<mpsc::Receiver<Vec<u8>>>,
) -> Result<(), &'static str> {
    let Some(mut frames) = frames else {
        return Ok(());
    };
    let mut pipe = stdin.expect("piped stdin for layers");
    let mut count = 0;
    while let Some(jpeg) = frames.recv().await {
        count += 1;
        if count > MAX_FRAMES
            || jpeg.len() > 8 * 1024 * 1024
            || !jpeg.starts_with(b"\xff\xd8")
            || !jpeg.ends_with(b"\xff\xd9")
        {
            return Err(INVALID);
        }
        pipe.write_all(&jpeg).await.map_err(failed)?;
    }
    (count > 0).then_some(()).ok_or(INVALID)
}

async fn track(
    output: impl AsyncRead + Unpin,
    seconds: Option<f64>,
    progress: &watch::Sender<u8>,
) -> Result<(), &'static str> {
    let mut lines = BufReader::new(output).lines();
    while let Some(line) = lines.next_line().await.map_err(failed)? {
        if let Some(total) = seconds
            && let Some(us) = line
                .strip_prefix("out_time_us=")
                .and_then(|s| s.parse::<u64>().ok())
        {
            let done = (Duration::from_micros(us).as_secs_f64() / total).min(1.0);
            let percent = 5 + numbers::truncated::<u8>(90.0 * done).unwrap_or(0);
            advance(progress, percent);
        }
    }
    Ok(())
}

fn advance(progress: &watch::Sender<u8>, percent: u8) {
    progress.send_if_modified(|last| {
        let changed = percent > *last;
        *last = (*last).max(percent);
        changed
    });
}
