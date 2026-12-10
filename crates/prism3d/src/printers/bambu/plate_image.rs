//! The slicer's plate image for a Bambu printer's job (#7): `Metadata/plate_N.png`, read out of
//! the job's 3MF on the printer over FTPS. Only the image is kept, never the 3MF.

use serde_json::Value;

use super::archive;
use super::device;
use super::ftps::Files;
use super::link::split_port;
use super::report;
use crate::printers::plate_image::Image;
use crate::printers::protocol::Target;

/// Where a print sent from a slicer leaves its 3MF: `/cache` for one sent through Bambu's cloud,
/// the storage's root for one sent over the LAN.
const FOLDERS: [&str; 2] = ["/cache/", "/"];

/// The plate image for `job`, while the printer's `report` still names that job.
pub async fn plate_image(
    report: &Value,
    target: Target<'_>,
    port: u16,
    job: &str,
) -> Option<Image> {
    let print = report.get("print")?;
    if report::parse(report).job_name.as_deref().map(str::trim) != Some(job) {
        return None;
    }
    let (host, _) = split_port(target.address);
    let mut files = Files::open(host, port, target.secret?).await?;
    let (path, size) = locate(&mut files, print).await?;
    let name = format!("Metadata/plate_{}.png", plate(print));
    let bytes = read(&mut files, &path, size, &name).await?;
    Image::new(bytes.into())
}

/// The first of the job's possible 3MFs that is on the printer, and its size.
async fn locate(files: &mut Files, print: &Value) -> Option<(String, u64)> {
    for path in candidates(print) {
        if let Some(size) = files.size(&path).await {
            return Some((path, size));
        }
    }
    None
}

/// Where the job's 3MF may be: the file the printer names when it is a 3MF, else one named for
/// the job in each folder.
fn candidates(print: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(file) = text(print, "gcode_file").filter(|file| file.ends_with(".3mf")) {
        paths.push(match file.starts_with('/') {
            true => file.to_string(),
            false => format!("/{file}"),
        });
    }
    let Some(name) = text(print, "subtask_name").filter(|name| !name.contains(['/', '\\'])) else {
        return paths;
    };
    let names = match name.ends_with(".3mf") {
        true => vec![name.to_string()],
        false => vec![format!("{name}.3mf"), format!("{name}.gcode.3mf")],
    };
    for folder in FOLDERS {
        paths.extend(names.iter().map(|name| format!("{folder}{name}")));
    }
    paths
}

/// The plate being printed, from a G-code path such as `/data/Metadata/plate_2.gcode`, else the
/// first.
fn plate(print: &Value) -> u32 {
    text(print, "gcode_file")
        .and_then(device::plate)
        .filter(|plate| *plate > 0)
        .unwrap_or(1)
}

fn text<'a>(print: &'a Value, key: &str) -> Option<&'a str> {
    print
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The entry `name` in the archive at `path`: its end, its directory if that is not in the end,
/// and the entry itself.
async fn read(files: &mut Files, path: &str, size: u64, name: &str) -> Option<Vec<u8>> {
    let tail_from = size.saturating_sub(archive::TAIL);
    let tail_len = usize::try_from(size - tail_from).ok()?;
    let tail = files.read(path, tail_from, tail_len).await?;
    let (offset, len) = archive::directory(&tail)?;
    let len = usize::try_from(len).ok()?;
    let directory = match offset.checked_sub(tail_from) {
        Some(within) => tail
            .get(usize::try_from(within).ok()?..)?
            .get(..len)?
            .to_vec(),
        None => files.read(path, offset, len).await?,
    };
    let entry = archive::find(&directory, name)?;
    let local = files.read(path, entry.offset, entry.span).await?;
    archive::contents(&entry, &local)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_3mf_is_looked_for_by_the_printers_file_then_by_the_jobs_name() {
        let print = json!({"gcode_file": "/data/Metadata/plate_2.gcode", "subtask_name": "Benchy"});
        assert_eq!(
            candidates(&print),
            [
                "/cache/Benchy.3mf",
                "/cache/Benchy.gcode.3mf",
                "/Benchy.3mf",
                "/Benchy.gcode.3mf"
            ]
        );
        assert_eq!(plate(&print), 2);
        let print = json!({"gcode_file": "Benchy.gcode.3mf", "subtask_name": "Benchy.gcode.3mf"});
        assert_eq!(
            candidates(&print),
            [
                "/Benchy.gcode.3mf",
                "/cache/Benchy.gcode.3mf",
                "/Benchy.gcode.3mf"
            ]
        );
        assert_eq!(plate(&print), 1);
        let print = json!({"subtask_name": "../etc/passwd"});
        assert!(candidates(&print).is_empty());
    }
}
