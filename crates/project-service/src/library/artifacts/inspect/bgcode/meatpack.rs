//! The file profile emitted by libbgcode's binarize/meatpack.cpp, not the
//! general serial protocol. Each block starts with packing and no-spaces on.

const ENABLE: &[u8] = b"\xff\xff\xfb";
const DISABLE: &[u8] = b"\xff\xff\xfa";
const NO_SPACES: &[u8] = b"\xff\xff\xf7";
const RESET: &[u8] = b"\xff\xff\xf9";

pub(super) fn unpack(data: &[u8], comments: bool) -> Option<Vec<u8>> {
    let mut data = data.strip_prefix(ENABLE)?.strip_prefix(NO_SPACES)?;
    if !comments {
        data = data.strip_suffix(RESET)?;
    }
    // Two characters per packed byte at most, each with at most one
    // restored space. The caller caps the input block before unpacking.
    let mut out = Vec::with_capacity(data.len() * 2);
    let mut compact = false;
    while !data.is_empty() {
        if data.starts_with(DISABLE) && comments {
            data = copy_comments(data.strip_prefix(DISABLE)?, &mut out)?;
            continue;
        }
        unpack_pair(&mut data, &mut out, &mut compact)?;
    }
    (!out.is_empty() && out.ends_with(b"\n")).then_some(out)
}

fn unpack_pair(data: &mut &[u8], out: &mut Vec<u8>, compact: &mut bool) -> Option<()> {
    let pair = take(data)?;
    // An odd-length line is padded with a second newline.
    if pair & 15 == 12 {
        if pair != 0xcc {
            return None;
        }
        out.push(b'\n');
        return Some(());
    }
    for nibble in [pair & 15, pair >> 4] {
        let ch = match nibble {
            15 => take(data)?,
            n => b"0123456789.E\nGX"[n as usize],
        };
        append(out, compact, ch);
    }
    Some(())
}

fn append(out: &mut Vec<u8>, compact: &mut bool, ch: u8) {
    if out.is_empty() || out.ends_with(b"\n") {
        *compact = ch == b'G';
    } else if ch == b' ' {
        *compact = false;
    } else if *compact && b"XYZEFIJR".contains(&ch) {
        out.push(b' ');
    }
    out.push(ch);
}

fn take(data: &mut &[u8]) -> Option<u8> {
    let (&byte, rest) = data.split_first()?;
    *data = rest;
    Some(byte)
}

// With packing disabled, accept only complete comment lines. A raw G-code
// string masquerading as a packed block must never qualify as a toolpath.
fn copy_comments<'a>(data: &'a [u8], out: &mut Vec<u8>) -> Option<&'a [u8]> {
    if !out.is_empty() && !out.ends_with(b"\n") {
        return None;
    }
    let end = data.iter().position(|&b| b == 0xff).unwrap_or(data.len());
    let (comments, rest) = data.split_at(end);
    if !comments.ends_with(b"\n")
        || !comments
            .split_inclusive(|&b| b == b'\n')
            .all(|line| line.trim_ascii_start().starts_with(b";"))
    {
        return None;
    }
    out.extend_from_slice(comments);
    if rest.is_empty() {
        Some(rest)
    } else {
        rest.strip_prefix(ENABLE).filter(|tail| !tail.is_empty())
    }
}
