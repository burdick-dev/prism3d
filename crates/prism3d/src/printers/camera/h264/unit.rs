//! Assemble one RTP access unit directly into MP4's length-prefixed sample format.

use super::Failure;

const LARGEST_FRAME: usize = 8 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Unit {
    pub data: Vec<u8>,
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
    /// None until the first slice, rather than treating a parameter set as a picture.
    pub key: Option<bool>,
    fragment: Vec<u8>,
}

impl Unit {
    pub fn fragmented(&self) -> bool {
        !self.fragment.is_empty()
    }

    /// False for a broken fragment chain: discard the whole picture and resync at an IDR.
    pub fn add(&mut self, payload: &[u8]) -> Result<bool, Failure> {
        let (&header, rest) = payload.split_first().ok_or(Failure::Unsupported)?;
        if header & 0x80 != 0 || rest.is_empty() {
            return Err(Failure::Unsupported);
        }
        match header & 0x1f {
            28 => return self.fu_a(header, rest),
            _ if self.fragmented() => return Ok(false),
            24 => self.stap_a(rest)?,
            _ => self.nal(payload)?,
        }
        Ok(true)
    }

    fn stap_a(&mut self, mut rest: &[u8]) -> Result<(), Failure> {
        while !rest.is_empty() {
            let (size, data) = rest.split_first_chunk::<2>().ok_or(Failure::Unsupported)?;
            let size = usize::from(u16::from_be_bytes(*size));
            let (nal, following) = data.split_at_checked(size).ok_or(Failure::Unsupported)?;
            self.nal(nal)?;
            rest = following;
        }
        Ok(())
    }

    fn fu_a(&mut self, indicator: u8, rest: &[u8]) -> Result<bool, Failure> {
        let (&flags, bytes) = rest.split_first().ok_or(Failure::Unsupported)?;
        let header = (indicator & 0x60) | (flags & 0x1f);
        let start = flags & 0x80 != 0;
        let end = flags & 0x40 != 0;
        match (start, end, self.fragment.first()) {
            (true, true, _) => return Err(Failure::Unsupported),
            (true, false, None) => self.fragment.push(header),
            (false, _, Some(first)) if *first == header => {}
            _ => return Ok(false),
        }
        if self.data.len() + self.fragment.len() + bytes.len() + 4 > LARGEST_FRAME {
            return Err(Failure::Unsupported);
        }
        self.fragment.extend_from_slice(bytes);
        if end {
            let nal = std::mem::take(&mut self.fragment);
            self.nal(&nal)?;
        }
        Ok(true)
    }

    fn nal(&mut self, nal: &[u8]) -> Result<(), Failure> {
        if nal.len() < 2 || nal[0] & 0x80 != 0 {
            return Err(Failure::Unsupported);
        }
        let kind = nal[0] & 0x1f;
        match kind {
            7 | 8 => {
                // avcC stores one SPS and one PPS, each with a 16-bit length.
                if nal.len() > usize::from(u16::MAX) || self.key.is_some() {
                    return Err(Failure::Unsupported);
                }
                let parameter = if kind == 7 {
                    &mut self.sps
                } else {
                    &mut self.pps
                };
                parameter.clear();
                parameter.extend_from_slice(nal);
                return Ok(());
            }
            1 | 5 => {
                let key = kind == 5;
                if self
                    .key
                    .replace(key)
                    .is_some_and(|previous| previous != key)
                {
                    return Err(Failure::Unsupported);
                }
            }
            6 | 9..=12 => {} // SEI, delimiter, end or filler
            _ => return Err(Failure::Unsupported),
        }
        if self.data.len() + nal.len() + 4 > LARGEST_FRAME {
            return Err(Failure::Unsupported);
        }
        let length = u32::try_from(nal.len()).map_err(|_too_long| Failure::Unsupported)?;
        self.data.extend_from_slice(&length.to_be_bytes());
        self.data.extend_from_slice(nal);
        Ok(())
    }
}
