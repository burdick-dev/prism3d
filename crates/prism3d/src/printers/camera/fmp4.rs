//! Fragmented MP4 for a browser's Media Source Extensions: an init segment that describes the one
//! H.264 track, then a fragment for each frame. The boxes follow ISO/IEC 14496-12; the sample entry
//! (`avc1` and its `avcC`) is retina's.

/// Sample flags for a key frame: it depends on no other frame.
const KEY_FRAME: u32 = 0x0200_0000;
/// Sample flags for any other frame: it depends on others and is not a sync sample.
const OTHER_FRAME: u32 = 0x0101_0000;
/// The identity matrix, in 16.16 and 2.30 fixed point.
const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// Writes a box of `kind` holding what `fill` writes, with its size filled in afterwards.
fn boxed(out: &mut Vec<u8>, kind: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(kind);
    fill(out);
    let size = u32::try_from(out.len() - start).expect("an MP4 box under 4 GiB");
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

/// A full box: a box that starts with a version and flags.
fn full(
    out: &mut Vec<u8>,
    kind: &[u8; 4],
    version: u8,
    flags: u32,
    fill: impl FnOnce(&mut Vec<u8>),
) {
    boxed(out, kind, |out| {
        out.extend_from_slice(&((u32::from(version) << 24) | flags).to_be_bytes());
        fill(out);
    });
}

fn words(out: &mut Vec<u8>, values: &[u32]) {
    for value in values {
        out.extend_from_slice(&value.to_be_bytes());
    }
}

/// The init segment for a track of `width` by `height` frames, timed in units of `timescale` per
/// second, whose sample entry is `entry`.
pub fn init(entry: &[u8], width: u32, height: u32, timescale: u32) -> Vec<u8> {
    let mut out = Vec::new();
    boxed(&mut out, b"ftyp", |out| {
        out.extend_from_slice(b"iso5");
        words(out, &[512]);
        out.extend_from_slice(b"iso5iso6mp41");
    });
    boxed(&mut out, b"moov", |out| {
        full(out, b"mvhd", 0, 0, |out| {
            // Created, modified, a millisecond timescale, and no duration: the stream is live.
            words(out, &[0, 0, 1000, 0, 0x0001_0000]);
            out.extend_from_slice(&[0x01, 0x00, 0, 0]);
            words(out, &[0, 0]);
            words(out, &MATRIX);
            words(out, &[0; 6]);
            words(out, &[2]);
        });
        boxed(out, b"trak", |out| {
            track(out, entry, width, height, timescale);
        });
        boxed(out, b"mvex", |out| {
            // Track 1, sample description 1, and no default duration, size, or flags.
            full(out, b"trex", 0, 0, |out| words(out, &[1, 1, 0, 0, 0]));
        });
    });
    out
}

fn track(out: &mut Vec<u8>, entry: &[u8], width: u32, height: u32, timescale: u32) {
    // Flags: enabled, and in the movie.
    full(out, b"tkhd", 0, 3, |out| {
        words(out, &[0, 0, 1, 0, 0, 0, 0, 0, 0]);
        words(out, &MATRIX);
        words(out, &[width << 16, height << 16]);
    });
    boxed(out, b"mdia", |out| {
        full(out, b"mdhd", 0, 0, |out| {
            words(out, &[0, 0, timescale, 0]);
            // Language "und", packed as three five-bit letters.
            out.extend_from_slice(&[0x55, 0xC4, 0, 0]);
        });
        full(out, b"hdlr", 0, 0, |out| {
            words(out, &[0]);
            out.extend_from_slice(b"vide");
            words(out, &[0, 0, 0]);
            out.extend_from_slice(b"Prism3D camera\0");
        });
        boxed(out, b"minf", |out| media_information(out, entry));
    });
}

/// The track's `minf`: a video header, the data reference, and the sample table.
fn media_information(out: &mut Vec<u8>, entry: &[u8]) {
    full(out, b"vmhd", 0, 1, |out| out.extend_from_slice(&[0; 8]));
    boxed(out, b"dinf", |out| {
        full(out, b"dref", 0, 0, |out| {
            words(out, &[1]);
            // The media is in this file.
            full(out, b"url ", 0, 1, |_| {});
        });
    });
    boxed(out, b"stbl", |out| {
        full(out, b"stsd", 0, 0, |out| {
            words(out, &[1]);
            out.extend_from_slice(entry);
        });
        // Every sample is described by the fragments, so these tables are empty.
        full(out, b"stts", 0, 0, |out| words(out, &[0]));
        full(out, b"stsc", 0, 0, |out| words(out, &[0]));
        full(out, b"stsz", 0, 0, |out| words(out, &[0, 0]));
        full(out, b"stco", 0, 0, |out| words(out, &[0]));
    });
}

/// One frame as a fragment: number `sequence`, decoded at `decode_time` and shown for `duration`,
/// both in the track's timescale. `data` is the frame's length-prefixed NAL units.
pub fn fragment(sequence: u32, decode_time: u64, duration: u32, key: bool, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 120);
    let mut offset_at = 0;
    let flags = if key { KEY_FRAME } else { OTHER_FRAME };
    boxed(&mut out, b"moof", |out| {
        full(out, b"mfhd", 0, 0, |out| words(out, &[sequence]));
        boxed(out, b"traf", |out| {
            // Default base is the moof, so the data offset below counts from its start.
            full(out, b"tfhd", 0, 0x02_0000, |out| words(out, &[1]));
            full(out, b"tfdt", 1, 0, |out| {
                out.extend_from_slice(&decode_time.to_be_bytes())
            });
            // Data offset, and each sample's duration, size, and flags.
            full(out, b"trun", 0, 0x0701, |out| {
                words(out, &[1]);
                offset_at = out.len();
                words(out, &[0]);
                let size = u32::try_from(data.len()).expect("a frame under 4 GiB");
                words(out, &[duration, size, flags]);
            });
        });
    });
    // The frame starts after the moof and the mdat's own eight-byte header.
    let offset = u32::try_from(out.len() + 8).expect("a small moof");
    out[offset_at..offset_at + 4].copy_from_slice(&offset.to_be_bytes());
    boxed(&mut out, b"mdat", |out| out.extend_from_slice(data));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The boxes in `data`, as (kind, body), checking that each box's size fits its parent.
    fn boxes(data: &[u8]) -> Vec<(String, &[u8])> {
        let mut found = Vec::new();
        let mut rest = data;
        while !rest.is_empty() {
            let size = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
            assert!(
                size >= 8 && size <= rest.len(),
                "box size {size} overruns its parent"
            );
            let kind = String::from_utf8(rest[4..8].to_vec()).unwrap();
            found.push((kind, &rest[8..size]));
            rest = &rest[size..];
        }
        found
    }

    fn child<'a>(data: &'a [u8], path: &[&str]) -> &'a [u8] {
        path.iter().fold(data, |data, kind| {
            boxes(data)
                .into_iter()
                .find(|(found, _)| found == kind)
                .unwrap_or_else(|| panic!("no {kind} box"))
                .1
        })
    }

    #[test]
    fn the_init_segment_describes_one_video_track_with_the_sample_entry_and_frame_size() {
        let entry = [0, 0, 0, 8, b'a', b'v', b'c', b'1'];
        let segment = init(&entry, 1280, 720, 90_000);
        let kinds: Vec<_> = boxes(&segment).into_iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, ["ftyp", "moov"]);
        let tkhd = child(&segment, &["moov", "trak", "tkhd"]);
        assert_eq!(
            &tkhd[tkhd.len() - 8..],
            &[0x05, 0x00, 0, 0, 0x02, 0xD0, 0, 0]
        );
        let mdhd = child(&segment, &["moov", "trak", "mdia", "mdhd"]);
        assert_eq!(u32::from_be_bytes(mdhd[12..16].try_into().unwrap()), 90_000);
        let hdlr = child(&segment, &["moov", "trak", "mdia", "hdlr"]);
        assert_eq!(&hdlr[8..12], b"vide");
        let stsd = child(&segment, &["moov", "trak", "mdia", "minf", "stbl", "stsd"]);
        assert_eq!(&stsd[8..], &entry);
        child(&segment, &["moov", "mvex", "trex"]);
    }

    #[test]
    fn a_fragment_points_at_its_frame_and_marks_only_key_frames_as_sync_samples() {
        let data = b"\0\0\0\x03abc";
        let key = fragment(7, 180_000, 3000, true, data);
        let kinds: Vec<_> = boxes(&key).into_iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, ["moof", "mdat"]);
        assert_eq!(child(&key, &["moof", "mfhd"])[4..], 7u32.to_be_bytes());
        assert_eq!(
            child(&key, &["moof", "traf", "tfdt"])[4..],
            180_000u64.to_be_bytes()
        );
        let trun = child(&key, &["moof", "traf", "trun"]);
        let word = |at: usize| u32::from_be_bytes(trun[at..at + 4].try_into().unwrap());
        let offset = word(8) as usize;
        assert_eq!(&key[offset..offset + data.len()], data);
        assert_eq!((word(12), word(16), word(20)), (3000, 7, KEY_FRAME));
        let other = fragment(8, 183_000, 3000, false, data);
        let trun = child(&other, &["moof", "traf", "trun"]);
        assert_eq!(trun[20..24], OTHER_FRAME.to_be_bytes());
    }
}
