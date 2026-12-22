//! One H.264 feed format for RTSP and WebRTC.

use bytes::Bytes;
use retina::codec::ParametersRef;

use super::super::failure::Problem;
use super::super::fmp4;
use super::super::pieces::{Keep, Piece};
use super::super::still::{self, Still};
use super::{Failure, Feed};

/// A camera that sends key frames further apart makes a new viewer wait for the next one.
const KEPT_FRAMES: usize = 300;
/// The codec and the init segment, which a new viewer always gets first.
const PRELUDE: usize = 2;

#[derive(Default)]
pub struct Output {
    pending: Option<Pending>,
    sequence: u32,
    kept: usize,
    decoding: Option<(Bytes, usize)>,
}

/// A frame waiting for the next one, which gives its duration.
struct Pending {
    elapsed: i64,
    key: bool,
    data: Bytes,
}

impl Output {
    /// Send new parameters only at a key frame, after finishing the previous frame.
    pub fn announce(
        &mut self,
        feed: &Feed,
        parameters: Option<ParametersRef<'_>>,
        timescale: u32,
    ) -> Result<(), Problem> {
        let Some(ParametersRef::Video(video)) = parameters else {
            return Err(Problem::new(Failure::Unsupported, "no video parameters"));
        };
        let entry = video
            .mp4_sample_entry()
            .build()
            .map_err(|error| Problem::new(Failure::Unsupported, error))?;
        let (width, height) = video.pixel_dimensions();
        let codec = serde_json::json!({
            "codec": video.rfc6381_codec(), "width": width, "height": height
        });
        feed.send(Piece::Codec(codec.to_string().into()), Keep::After(0));
        let init = fmp4::init(&entry, width, height, timescale);
        feed.send(Piece::Init(init.into()), Keep::After(1));
        self.decoding = still::parameters(video.extra_data());
        Ok(())
    }

    pub fn hold(&mut self, feed: &Feed, elapsed: i64, key: bool, data: Vec<u8>) {
        let data = Bytes::from(data);
        if key && let Some((parameters, length)) = &self.decoding {
            feed.keep_still(Still::H264 {
                parameters: parameters.clone(),
                length: *length,
                frame: data.clone(),
                jpeg: Default::default(),
            });
        }
        self.pending = Some(Pending { elapsed, key, data });
    }

    /// Finish the pending frame at the next frame's time, if there is one.
    pub fn finish(&mut self, feed: &Feed, elapsed: i64) -> Result<bool, Problem> {
        let Some(last) = self.pending.take() else {
            return Ok(false);
        };
        // The fragments carry no composition offsets, so B-frames would play out of order.
        if elapsed < last.elapsed {
            return Err(Problem::new(
                Failure::Unsupported,
                "B-frames (reordered timestamps)",
            ));
        }
        let duration = u32::try_from(elapsed - last.elapsed).unwrap_or(1).max(1);
        let decode_time = u64::try_from(last.elapsed).unwrap_or(0);
        self.sequence = self.sequence.wrapping_add(1);
        let bytes = fmp4::fragment(self.sequence, decode_time, duration, last.key, &last.data);
        let keep = match (last.key, self.kept < KEPT_FRAMES) {
            (true, _) => Keep::After(PRELUDE),
            (false, true) => Keep::Appended,
            (false, false) => Keep::First(PRELUDE),
        };
        self.kept = if last.key { 1 } else { self.kept + 1 };
        feed.send(
            Piece::Frame {
                bytes: bytes.into(),
                key: last.key,
            },
            keep,
        );
        Ok(true)
    }
}
