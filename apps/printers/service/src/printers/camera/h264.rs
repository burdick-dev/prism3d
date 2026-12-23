//! One WebRTC H.264 RTP stream (RFC 6184, non-interleaved mode).

mod output;
mod unit;

#[cfg(test)]
mod tests;

use retina::codec::FrameFormat;
use retina::codec::ParametersRef;
use retina::codec::h264::parameters_from_sps_and_pps;

use super::failure::Failure;
use super::pieces::Feed;
pub(super) use output::Output;
use unit::Unit;

const TIMESCALE: u32 = 90_000;
/// Wait for short bursts of reordered UDP packets, not a whole missing frame.
const WINDOW: u16 = 8;

#[derive(Default)]
pub(in crate::printers) struct Video {
    next: Option<u16>,
    queued: Vec<Packet>,
    stream: Stream,
}

struct Packet {
    sequence: u16,
    timestamp: u32,
    marker: bool,
    payload: Vec<u8>,
}

impl Video {
    pub(in crate::printers) fn needs_keyframe(&self) -> bool {
        !self.stream.ready || self.stream.changed
    }

    /// True only when at least one fragment reached the feed. Like RTSP, the first complete
    /// key frame supplies a still immediately but waits for the next frame for its duration.
    pub(in crate::printers) fn push(
        &mut self,
        feed: &Feed,
        sequence: u16,
        timestamp: u32,
        marker: bool,
        payload: &[u8],
    ) -> Result<bool, Failure> {
        let next = self.next.get_or_insert(sequence);
        let ahead = sequence.wrapping_sub(*next);
        if ahead > i16::MAX as u16 || self.queued.iter().any(|p| p.sequence == sequence) {
            return Ok(false); // late or duplicate
        }
        let mut sent = false;
        if ahead == 0 {
            sent = self.stream.packet(feed, timestamp, marker, payload)?;
            *next = next.wrapping_add(1);
        } else {
            // At most WINDOW UDP payloads retained between calls.
            if payload.len() > usize::from(u16::MAX) {
                return Err(Failure::Unsupported);
            }
            self.queued.push(Packet {
                sequence,
                timestamp,
                marker,
                payload: payload.to_vec(),
            });
        }
        Ok(self.drain(feed)? || sent)
    }

    fn drain(&mut self, feed: &Feed) -> Result<bool, Failure> {
        let next = self.next.as_mut().expect("sequence initialized");
        let mut sent = false;
        self.queued
            .sort_unstable_by_key(|p| std::cmp::Reverse(p.sequence.wrapping_sub(*next)));
        while let Some(packet) = self.queued.last() {
            let gap = packet.sequence != *next;
            let newest = self.queued[0].sequence;
            if gap && newest.wrapping_sub(*next) <= WINDOW {
                break;
            }
            if gap {
                self.stream.discard(Picture::Gap);
            }
            let packet = self.queued.pop().expect("queued RTP packet");
            *next = packet.sequence.wrapping_add(1);
            sent |= self
                .stream
                .packet(feed, packet.timestamp, packet.marker, &packet.payload)?;
        }
        Ok(sent)
    }
}

#[derive(Default)]
enum Picture {
    #[default]
    Idle,
    Reading(u32),
    /// First media packet after the gap may still be the tail of a damaged picture.
    Gap,
    Damaged(u32),
}

#[derive(Default)]
struct Stream {
    picture: Picture,
    unit: Unit,
    sps: Vec<u8>,
    pps: Vec<u8>,
    changed: bool,
    ready: bool,
    last: Option<u32>,
    elapsed: i64,
    output: Output,
}

impl Stream {
    fn discard(&mut self, picture: Picture) {
        self.unit = Unit::default();
        self.picture = picture;
        self.ready = false;
    }

    fn packet(
        &mut self,
        feed: &Feed,
        timestamp: u32,
        marker: bool,
        payload: &[u8],
    ) -> Result<bool, Failure> {
        // Padding consumes sequence numbers but its timestamp and marker don't delimit video.
        if payload.is_empty() {
            return Ok(false);
        }
        match self.picture {
            Picture::Gap => {
                self.picture = Picture::Damaged(timestamp);
                return Ok(false);
            }
            Picture::Damaged(at) if at == timestamp => return Ok(false),
            // Never carry an unmarked access unit into the next picture.
            Picture::Reading(at) if at != timestamp => self.discard(Picture::Idle),
            _ => {}
        }
        if !self.unit.add(payload)? || marker && self.unit.fragmented() {
            self.discard(Picture::Damaged(timestamp));
            return Ok(false);
        }
        if !marker {
            self.picture = Picture::Reading(timestamp);
            return Ok(false);
        }
        self.picture = Picture::Idle;
        self.complete(feed, timestamp)
    }

    /// Only intact access units supply parameters, even when sent without a slice.
    fn parameters(&mut self, sps: Vec<u8>, pps: Vec<u8>) {
        if !sps.is_empty() && sps != self.sps {
            self.sps = sps;
            self.changed = true;
        }
        if !pps.is_empty() && pps != self.pps {
            self.pps = pps;
            self.changed = true;
        }
    }

    fn complete(&mut self, feed: &Feed, timestamp: u32) -> Result<bool, Failure> {
        let unit = std::mem::take(&mut self.unit);
        self.parameters(unit.sps, unit.pps);
        let Some(key) = unit.key else {
            return Ok(false);
        };
        if self.sps.is_empty() || self.pps.is_empty() || (!key && (!self.ready || self.changed)) {
            return Ok(false);
        }
        if let Some(last) = self.last.replace(timestamp) {
            // Read the difference as signed, so a timestamp that steps back counts back.
            self.elapsed += i64::from(timestamp.wrapping_sub(last).cast_signed());
        }
        let sent = self
            .output
            .finish(feed, self.elapsed)
            .map_err(|e| e.failure)?;
        if self.changed {
            let video =
                parameters_from_sps_and_pps(&self.sps, &self.pps, FrameFormat::MP4.h26x_framing)
                    .map_err(|_unsupported_parameters| Failure::Unsupported)?;
            self.output
                .announce(feed, Some(ParametersRef::Video(&video)), TIMESCALE)
                .map_err(|e| e.failure)?;
            self.changed = false;
        }
        self.ready = true;
        self.output.hold(feed, self.elapsed, key, unit.data);
        Ok(sent)
    }
}
