//! FFmpeg and ffprobe share the same input restrictions. No guessing the
//! demuxer from uploaded data, no playlists, no external QuickTime tracks.

use std::process::Stdio;

use tokio::process::Command;

use super::{Edit, INVALID, MAX_VIDEO};

pub(super) fn video(bytes: &[u8]) -> Result<&'static str, &'static str> {
    match (bytes.get(..4), bytes.get(8..12)) {
        (Some(b"RIFF"), Some(b"AVI ")) => Ok("avi"),
        _ if bytes.get(4..8) == Some(b"ftyp") => Ok("mov"),
        _ => Err(INVALID),
    }
}

pub(super) fn input(command: &mut Command, format: &str, name: &str) {
    let protocol = if format == "mjpeg" { "pipe" } else { "file" };
    command.args(["-protocol_whitelist", protocol, "-format_whitelist", format]);
    command.args(["-f", format, "-threads", "1", "-max_streams", "8"]);
    if format == "mov" {
        command.args(["-enable_drefs", "0", "-use_absolute_path", "0"]);
    }
    if matches!(format, "mov" | "avi" | "mjpeg") {
        command.args(["-max_pixels", "16777216"]);
    }
    command.args(["-i", name]);
}

pub(super) fn layers(command: &mut Command, rotation: i16) -> Result<(), &'static str> {
    let rotate = match rotation {
        0 => "",
        90 => ",transpose=clock",
        180 => ",hflip,vflip",
        270 => ",transpose=cclock",
        _ => return Err(INVALID),
    };
    command
        .stdin(Stdio::piped())
        .args(["-framerate", "24", "-noautorotate"]);
    input(command, "mjpeg", "pipe:0");
    // A resolution change rebuilds the filter graph. Keep timing on the
    // demuxer so rebuilding a graph cannot discard a buffered layer.
    let filter = format!(
        "scale=1280:720:force_original_aspect_ratio=decrease:force_divisible_by=2,\
         pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1{rotate}"
    );
    command.args(["-map", "0:V:0", "-an", "-vf", &filter]);
    Ok(())
}

pub(super) fn native(command: &mut Command, format: &str) {
    input(command, format, "video");
    command.args(["-map", "0:V:0", "-map", "0:a:0?"]);
    command.args([
        "-vf",
        "fps=24,scale='min(iw,1920)':'min(ih,1920)':force_original_aspect_ratio=decrease:force_divisible_by=2",
    ]);
}

pub(super) fn edit(command: &mut Command, edit: &Edit, music: Option<&str>, seconds: f64) {
    // Trim on the source clock, then bound both streams on the output clock.
    command.args(["-ss", &format!("{:.6}", edit.start)]);
    command.args(["-t", &format!("{:.6}", edit.end - edit.start)]);
    input(command, "mov", "video");
    if let Some(format) = music {
        command.args(["-stream_loop", "-1"]);
        input(command, format, "music");
    }
    command.args(["-map", "0:V:0", "-t", &format!("{seconds:.6}")]);
    let speed = edit.speed;
    command.args([
        "-vf",
        &format!("settb=AVTB,setpts=(PTS-STARTPTS)/{speed},fps=24"),
    ]);
    if music.is_some() {
        let gain = f64::from(edit.volume) / 100.0;
        command.args(["-map", "1:a:0", "-af", &format!("volume={gain}")]);
    } else {
        // Above 2x a single atempo skips samples rather than blending them.
        let tempo = if speed == 4.0 {
            "atempo=2,atempo=2".to_owned()
        } else {
            format!("atempo={speed}")
        };
        command.args(["-map", "0:a:0?", "-af", &tempo]);
    }
}

pub(super) fn output(command: &mut Command) {
    command.args(["-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"]);
    command.args(["-c:v", "libx264", "-threads", "2", "-preset", "veryfast"]);
    command.args([
        "-pix_fmt", "yuv420p", "-c:a", "aac", "-ac", "2", "-ar", "48000",
    ]);
    command.args([
        "-movflags",
        "+faststart",
        "-fs",
        &(MAX_VIDEO + 1).to_string(),
    ]);
    command.args(["-f", "mp4", "movie.mp4"]);
}
