//! Reading one file out of a 3MF, which is a zip archive, from only the parts of it needed: the
//! central directory at its end, then the one entry. A 3MF can be tens of megabytes; its plate
//! image is a few tens of kilobytes.

use crate::printers::plate_image::MAX_BYTES;

/// The end of a zip archive without a comment.
const END: usize = 22;
/// The most of an archive's end read to find its directory: the end and the longest comment.
pub const TAIL: u64 = (END + u16::MAX as usize) as u64;
/// The largest central directory read. A 3MF's lists a handful of files.
const DIRECTORY: u32 = 4 * 1024 * 1024;
/// Room for an entry's local name and extra fields, which may differ from the directory's.
const LOCAL_SLACK: usize = 1024;

/// Where an archive's central directory is, from the bytes at its end.
pub fn directory(tail: &[u8]) -> Option<(u64, u32)> {
    let at = (0..=tail.len().checked_sub(END)?)
        .rev()
        .find(|&at| tail[at..].starts_with(b"PK\x05\x06"))?;
    let end = &tail[at..];
    let size = u32_at(end, 12)?;
    let offset = u32_at(end, 16)?;
    // A ZIP64 archive marks these as all ones; no 3MF is large enough to need one.
    if size == u32::MAX || offset == u32::MAX || size > DIRECTORY {
        return None;
    }
    Some((u64::from(offset), size))
}

/// One file in an archive, as the central directory lists it.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    method: u16,
    compressed: usize,
    uncompressed: usize,
    pub offset: u64,
    /// How much to read from `offset` for the whole entry.
    pub span: usize,
}

/// The entry named `name` in a central directory.
pub fn find(directory: &[u8], name: &str) -> Option<Entry> {
    let mut at = 0;
    while directory.get(at..)?.starts_with(b"PK\x01\x02") {
        let header = &directory[at..];
        let name_len = usize::from(u16_at(header, 28)?);
        let extra_len = usize::from(u16_at(header, 30)?);
        let comment_len = usize::from(u16_at(header, 32)?);
        if header.get(46..46 + name_len)? == name.as_bytes() {
            let compressed = usize::try_from(u32_at(header, 20)?).ok()?;
            let uncompressed = usize::try_from(u32_at(header, 24)?).ok()?;
            if compressed > MAX_BYTES || uncompressed > MAX_BYTES {
                return None;
            }
            return Some(Entry {
                method: u16_at(header, 10)?,
                compressed,
                uncompressed,
                offset: u64::from(u32_at(header, 42)?),
                span: 30 + name_len + extra_len + LOCAL_SLACK + compressed,
            });
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    None
}

/// The entry's contents, from the bytes read at its offset: stored, or deflated.
pub fn contents(entry: &Entry, local: &[u8]) -> Option<Vec<u8>> {
    if !local.starts_with(b"PK\x03\x04") {
        return None;
    }
    let start = 30 + usize::from(u16_at(local, 26)?) + usize::from(u16_at(local, 28)?);
    let data = local.get(start..start + entry.compressed)?;
    let contents = match entry.method {
        0 => data.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, MAX_BYTES).ok()?,
        _ => return None,
    };
    (contents.len() == entry.uncompressed).then_some(contents)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A zip archive of `files`, each deflated unless `stored`, with `comment` at its end.
    pub fn zip(files: &[(&str, &[u8], bool)], comment: &[u8]) -> Vec<u8> {
        let mut archive = Vec::new();
        let mut directory = Vec::new();
        for (name, contents, stored) in files {
            let (method, data) = if *stored {
                (0_u16, contents.to_vec())
            } else {
                (8, miniz_oxide::deflate::compress_to_vec(contents, 6))
            };
            let offset = archive.len() as u32;
            let sizes = [data.len() as u32, contents.len() as u32];
            archive.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00");
            archive.extend_from_slice(&method.to_le_bytes());
            archive.extend_from_slice(&[0; 8]);
            sizes
                .iter()
                .for_each(|size| archive.extend_from_slice(&size.to_le_bytes()));
            archive.extend_from_slice(&(name.len() as u16).to_le_bytes());
            archive.extend_from_slice(&3_u16.to_le_bytes());
            archive.extend_from_slice(name.as_bytes());
            archive.extend_from_slice(b"xyz");
            archive.extend_from_slice(&data);
            directory.extend_from_slice(b"PK\x01\x02\x14\x00\x14\x00\x00\x00");
            directory.extend_from_slice(&method.to_le_bytes());
            directory.extend_from_slice(&[0; 8]);
            sizes
                .iter()
                .for_each(|size| directory.extend_from_slice(&size.to_le_bytes()));
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let offset = archive.len() as u32;
        archive.extend_from_slice(&directory);
        archive.extend_from_slice(b"PK\x05\x06\x00\x00\x00\x00");
        let count = (files.len() as u16).to_le_bytes();
        archive.extend_from_slice(&count);
        archive.extend_from_slice(&count);
        archive.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        archive.extend_from_slice(&offset.to_le_bytes());
        archive.extend_from_slice(&(comment.len() as u16).to_le_bytes());
        archive.extend_from_slice(comment);
        archive
    }

    fn read(archive: &[u8], name: &str) -> Option<Vec<u8>> {
        let tail_from = archive.len().saturating_sub(TAIL as usize);
        let (offset, size) = directory(&archive[tail_from..])?;
        let offset = offset as usize;
        let entry = find(&archive[offset..offset + size as usize], name)?;
        let from = entry.offset as usize;
        contents(
            &entry,
            &archive[from..(from + entry.span).min(archive.len())],
        )
    }

    #[test]
    fn a_deflated_or_stored_entry_is_read_by_name() {
        let plate = vec![7_u8; 5000];
        let archive = zip(
            &[
                ("3D/3dmodel.model", b"<model/>", false),
                ("Metadata/plate_1.png", b"first", true),
                ("Metadata/plate_2.png", &plate, false),
            ],
            b"a comment",
        );
        assert_eq!(read(&archive, "Metadata/plate_2.png"), Some(plate));
        assert_eq!(
            read(&archive, "Metadata/plate_1.png").as_deref(),
            Some(&b"first"[..])
        );
        assert_eq!(read(&archive, "Metadata/plate_3.png"), None);
    }

    #[test]
    fn what_is_not_a_plain_zip_is_not_read() {
        assert_eq!(directory(b"not an archive at all, just some bytes"), None);
        let mut zip64 = zip(&[("a", b"a", true)], b"");
        let end = zip64.len() - END;
        zip64[end + 16..end + 20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(directory(&zip64[end..]), None);

        let archive = zip(&[("a", b"abc", true)], b"");
        let (offset, size) = directory(&archive).unwrap();
        let mut entry = find(&archive[offset as usize..][..size as usize], "a").unwrap();
        entry.uncompressed = 4;
        assert_eq!(contents(&entry, &archive), None);
    }
}
