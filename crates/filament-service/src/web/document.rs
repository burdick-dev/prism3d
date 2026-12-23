use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::Path;

// Release HTML contains the bootstrap and asset references, not the app bundles.
pub(super) const DOCUMENT_LIMIT: usize = 256 * 1024;

enum Entry {
    Standalone,
    LegacyIndex,
}

impl Entry {
    const fn name(&self) -> &'static str {
        match self {
            Self::Standalone => "standalone.html",
            Self::LegacyIndex => "index.html",
        }
    }
}

pub(super) async fn standalone(root: &Path) -> io::Result<String> {
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || select(&root))
        .await
        .map_err(io::Error::other)?
}

fn select(root: &Path) -> io::Result<String> {
    // The operator may point the web root at a packaged installation via a symlink.
    // Resolve it once; document filenames are fixed leaves beneath that directory.
    let root = root.canonicalize()?;
    let read = reader(&root)?;
    match read_bounded(read(Entry::Standalone)) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let index = read_bounded(read(Entry::LegacyIndex))?;
            if index.contains(r#"id="prism3d-release""#) {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "missing standalone release document",
                ));
            }
            Ok(index)
        }
        result => result,
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn reader(root: &Path) -> io::Result<impl Fn(Entry) -> io::Result<File>> {
    let directory = prism3d_storage::directory(root)?;
    Ok(move |entry: Entry| prism3d_storage::regular_file(&directory, entry.name().as_ref()))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn reader(root: &Path) -> io::Result<impl Fn(Entry) -> io::Result<File>> {
    if !root.metadata()?.is_dir() {
        return Err(ErrorKind::NotADirectory.into());
    }
    let root = root.to_owned();
    Ok(move |entry: Entry| {
        let candidate = root.join(entry.name()).canonicalize()?;
        if candidate.parent() != Some(root.as_path()) || !candidate.metadata()?.is_file() {
            return Err(ErrorKind::InvalidData.into());
        }
        File::open(candidate)
    })
}

fn read_bounded(file: io::Result<File>) -> io::Result<String> {
    let mut html = String::new();
    let limit = u64::try_from(DOCUMENT_LIMIT).map_err(io::Error::other)?;
    file?.take(limit + 1).read_to_string(&mut html)?;
    if html.len() > DOCUMENT_LIMIT {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Filament document exceeds its byte limit",
        ));
    }
    Ok(html)
}
