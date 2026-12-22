//! One FFmpeg process per open USB feed. Only its encoded JPEGs leave the process.

use std::path::Path;
use std::process::Stdio;

use bytes::BytesMut;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::{Instant, timeout_at};

use super::super::mjpeg::take_frame;
use super::super::pieces::{Keep, Piece};
use super::super::still::Still;
use super::super::{Failure, Feed, WAIT};

// More than the uncompressed RGB pixels in a 1280 × 960 picture.
const MAX_FRAME: usize = 4 * 1024 * 1024;
const FILTER: &str = "fps=12,scale='min(iw,1280)':'min(ih,960)':\
                      force_original_aspect_ratio=decrease:force_divisible_by=2";

/// `device` is a validated capture node. Only an explicitly selected test pattern uses `None`.
pub(super) async fn read(
    device: Option<&Path>,
    feed: &Feed,
    verify: impl Future<Output = bool>,
) -> Failure {
    run(ffmpeg(device), feed, verify).await
}

fn ffmpeg(device: Option<&Path>) -> Command {
    let mut command = Command::new("/usr/bin/ffmpeg");
    command.args(["-nostdin", "-loglevel", "error", "-filter_threads", "1"]);
    if let Some(path) = device {
        // Negotiate the camera's native format; only constrain the output.
        command.args(["-f", "v4l2", "-i"]).arg(path);
    } else {
        command.args(["-re", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=12"]);
    }
    command
        .args(["-an", "-sn", "-dn", "-vf", FILTER])
        .args(["-c:v", "mjpeg", "-threads", "1", "-q:v", "5"])
        .args(["-f", "image2pipe", "pipe:1"]);
    command
}

async fn run(mut command: Command, feed: &Feed, verify: impl Future<Output = bool>) -> Failure {
    let Ok(mut child) = command
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    else {
        return Failure::Unreachable;
    };
    // The feed aborts this task when the last viewer leaves. Keep the child here, not in a worker.
    frames(child.stdout.as_mut().expect("piped stdout"), feed, verify).await
}

async fn frames(
    mut output: impl AsyncRead + Unpin,
    feed: &Feed,
    verify: impl Future<Output = bool>,
) -> Failure {
    let mut check = Some(verify);
    let mut buffer = BytesMut::new();
    let mut chunk = vec![0; 64 * 1024];
    let mut started = Instant::now();
    loop {
        let deadline = started + WAIT;
        let limit = chunk.len().min(MAX_FRAME - buffer.len());
        if limit == 0 {
            return Failure::Unsupported;
        }
        let count = match timeout_at(deadline, output.read(&mut chunk[..limit])).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return Failure::Unreachable,
            Ok(Ok(count)) => count,
        };
        // Avoid rescanning a growing frame on every pipe read. The end marker can straddle reads.
        let from = buffer.len().saturating_sub(1);
        buffer.extend_from_slice(&chunk[..count]);
        if !buffer[from..].windows(2).any(|pair| pair == [0xff, 0xd9]) {
            continue;
        }
        let received = Instant::now();
        while let Some(bytes) = take_frame(&mut buffer) {
            if let Some(verify) = check.take()
                && !timeout_at(deadline, verify).await.unwrap_or(false)
            {
                return Failure::Unreachable;
            }
            feed.keep_since(started, Still::Jpeg(bytes.clone()));
            started = received;
            feed.send(Piece::Frame { bytes, key: true }, Keep::After(0));
        }
    }
}

#[cfg(test)]
mod tests;
