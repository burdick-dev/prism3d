//! Prusa binary G-code v1: https://github.com/prusa3d/libbgcode/blob/main/doc/specifications.md
//! Verify one block at a time. Only G-code contributes to toolpath recognition;
//! metadata and thumbnails remain in the untouched original.
mod meatpack;
#[cfg(test)]
mod tests;

use std::io::{self, BufRead, BufReader, Read};

use bitstream_io::{BigEndian, BitRead, BitReader};
use flate2::{CrcReader, Decompress, FlushDecompress, Status};

use super::{ApiError, Plate, Reader, Toolpath, checked_text, unsupported};

const FILE: u16 = 0;
const GCODE: u16 = 1;
const SLICER: u16 = 2;
const PRINTER: u16 = 3;
const PRINT: u16 = 4;
const THUMBNAIL: u16 = 5;

const MAX_BLOCK: usize = 1024 * 1024;
const MAX_BLOCKS: usize = 32_768;
const MAX_TOTAL: usize = 256 * 1024 * 1024;

fn read_error(error: io::Error) -> ApiError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        unsupported()
    } else {
        ApiError::local("read staged BGCODE")
    }
}

fn bytes<const N: usize>(input: &mut impl Read) -> Result<[u8; N], ApiError> {
    let mut buf = [0; N];
    input.read_exact(&mut buf).map_err(read_error)?;
    Ok(buf)
}

fn word(input: &mut impl Read) -> Result<u16, ApiError> {
    Ok(u16::from_le_bytes(bytes(input)?))
}

fn follows(previous: Option<u16>, next: u16) -> bool {
    matches!(
        (previous, next),
        (None, FILE | PRINTER)
            | (Some(FILE), PRINTER)
            | (Some(PRINTER | THUMBNAIL), THUMBNAIL | PRINT)
            | (Some(PRINT), SLICER)
            | (Some(SLICER | GCODE), GCODE)
    )
}

fn file_header(input: &mut impl Read) -> Result<bool, ApiError> {
    if bytes::<8>(input)? != *b"GCDE\x01\0\0\0" {
        return Err(unsupported());
    }
    match word(input)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(unsupported()),
    }
}

pub(super) fn scan(input: impl Read) -> Result<Plate, ApiError> {
    let mut input = BufReader::new(Reader(input));
    let checksum = file_header(&mut input)?;
    let mut previous = None;
    let mut toolpath = Toolpath::default();
    let mut remaining = MAX_TOTAL;
    let mut count = 0;
    let mut complete_line = true;
    while !input.fill_buf().map_err(read_error)?.is_empty() {
        count += 1;
        if count > MAX_BLOCKS || !complete_line {
            return Err(unsupported());
        }
        let mut block = CrcReader::new(&mut input);
        let kind = word(&mut block)?;
        if !follows(previous, kind) {
            return Err(unsupported());
        }
        previous = Some(kind);
        let data = payload(block, kind, checksum, &mut remaining)?;
        if kind == GCODE {
            for line in data.split_inclusive(|&b| b == b'\n') {
                toolpath.line(line)?;
            }
            // libbgcode splits on line boundaries. Don't let a comment or a
            // partial command in one block change the meaning of the next.
            complete_line = data.ends_with(b"\n");
        }
    }
    toolpath.finish(None)
}

struct Block {
    compression: u16,
    encoding: u16,
    size: usize,
    stored: usize,
}

fn block_header(input: &mut impl Read, kind: u16) -> Result<Block, ApiError> {
    let compression = word(input)?;
    let size = u32::from_le_bytes(bytes(input)?) as usize;
    let stored = match compression {
        0 => size,
        1..=3 if kind != THUMBNAIL => u32::from_le_bytes(bytes(input)?) as usize,
        _ => return Err(unsupported()),
    };
    let encoding = word(input)?;
    if kind == THUMBNAIL && (word(input)? == 0 || word(input)? == 0) {
        return Err(unsupported());
    }
    Ok(Block {
        compression,
        encoding,
        size,
        stored,
    })
}

fn payload(
    mut block: CrcReader<&mut impl Read>,
    kind: u16,
    checksum: bool,
    remaining: &mut usize,
) -> Result<Vec<u8>, ApiError> {
    let Block {
        compression,
        encoding,
        size,
        stored,
    } = block_header(&mut block, kind)?;
    let budget = stored.max(size);
    if budget > MAX_BLOCK || budget > *remaining {
        return Err(unsupported());
    }
    let mut data = vec![0; stored];
    block.read_exact(&mut data).map_err(read_error)?;
    if checksum && block.crc().sum() != u32::from_le_bytes(bytes(block.into_inner())?) {
        return Err(unsupported());
    }
    let data = match compression {
        0 => data,
        1 => inflate(&data, size).ok_or_else(unsupported)?,
        _ => heatshrink(&data, size, if compression == 2 { 11 } else { 12 })
            .ok_or_else(unsupported)?,
    };
    let data = decode(kind, encoding, data)?;
    // Charge the largest representation, including restored MeatPack spaces.
    *remaining = remaining
        .checked_sub(budget.max(data.len()))
        .ok_or_else(unsupported)?;
    Ok(data)
}

fn decode(kind: u16, encoding: u16, data: Vec<u8>) -> Result<Vec<u8>, ApiError> {
    match (kind, encoding) {
        (GCODE, 0) if !data.is_empty() => Ok(data),
        (GCODE, 1 | 2) => meatpack::unpack(&data, encoding == 2).ok_or_else(unsupported),
        // Check the declared image's signature without decoding untrusted pixels.
        (THUMBNAIL, 0) if data.starts_with(b"\x89PNG\r\n\x1a\n") => Ok(data),
        (THUMBNAIL, 1) if data.starts_with(b"\xff\xd8\xff") => Ok(data),
        (THUMBNAIL, 2) if data.starts_with(b"qoif") => Ok(data),
        (FILE | SLICER | PRINTER | PRINT, 0) => {
            for line in data.split(|&b| b == b'\n') {
                let text = checked_text(line)?;
                if !text.is_empty() && !text.split_once('=').is_some_and(|(k, _)| !k.is_empty()) {
                    return Err(unsupported());
                }
            }
            Ok(data)
        }
        _ => Err(unsupported()),
    }
}

// libbgcode uses zlib framing. Require the trailer and exact lengths in both
// directions, not just a decoded prefix of the declared size.
fn inflate(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut decoder = Decompress::new(true);
    let mut out = vec![0; size + 1];
    let status = decoder
        .decompress(data, &mut out, FlushDecompress::Finish)
        .ok()?;
    if status != Status::StreamEnd
        || decoder.total_in() != data.len() as u64
        || decoder.total_out() != size as u64
    {
        return None;
    }
    out.truncate(size);
    Some(out)
}

// Heatshrink has no end marker. Stop at the declared length, permitting only
// zero bits to finish the last byte, never an incomplete extra token.
fn heatshrink(data: &[u8], size: usize, window: u32) -> Option<Vec<u8>> {
    let mut bits = BitReader::endian(data, BigEndian);
    let mut out = Vec::with_capacity(size);
    while out.len() < size {
        if bits.read_bit().ok()? {
            out.push(bits.read::<8, u8>().ok()?);
        } else {
            let distance = usize::from(bits.read_var::<u16>(window).ok()?) + 1;
            let length = usize::from(bits.read::<4, u8>().ok()?) + 1;
            let start = out.len().checked_sub(distance)?;
            if length > size - out.len() {
                return None;
            }
            for index in start..start + length {
                out.push(out[index]);
            }
        }
    }
    while !bits.byte_aligned() {
        if bits.read_bit().ok()? {
            return None;
        }
    }
    bits.into_reader().is_empty().then_some(out)
}
