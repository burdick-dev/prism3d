//! A camera's latest picture, for a snapshot (#7): a JPEG camera's frame as it sent it, or an
//! H.264 camera's latest key frame, decoded with openh264 and encoded as a JPEG.

use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use tokio::sync::{Mutex, Semaphore};

/// The largest picture decoded, on either side. A printer's camera is at most 4K.
const LARGEST: usize = 8192;
/// How closely a decoded picture is kept: a photo of a print, not an archive.
const QUALITY: u8 = 85;

// Bound playback work across cameras, not just across viewers of one camera.
// Snapshot and diagnostic requests never have to queue for these permits.
static PLAYBACK: Semaphore = Semaphore::const_new(2);

#[derive(Debug, Default)]
pub struct Conversion {
    cached: OnceLock<Option<Bytes>>,
    playback: Arc<Mutex<()>>,
}

/// The newest picture a snapshot can be made from.
#[derive(Clone, Debug)]
pub enum Still {
    Jpeg(Bytes),
    /// A key frame as the camera sent it, each unit led by its length in `length` bytes, and the
    /// stream's parameters, already in Annex B form.
    H264 {
        parameters: Bytes,
        length: usize,
        frame: Bytes,
        /// One conversion of this key frame shared by snapshots and all limited viewers.
        jpeg: Arc<Conversion>,
    },
}

impl Still {
    /// The picture as a JPEG. Decoding is work for a blocking thread.
    pub fn jpeg(&self) -> Option<Bytes> {
        match self {
            Still::Jpeg(jpeg) => Some(jpeg.clone()),
            Still::H264 {
                parameters,
                length,
                frame,
                jpeg,
            } => jpeg
                .cached
                .get_or_init(|| {
                    let mut stream = parameters.to_vec();
                    stream.extend(annex_b(frame, *length)?);
                    decoded(&stream).map(Bytes::from)
                })
                .clone(),
        }
    }

    pub(super) async fn picture(self) -> Option<Bytes> {
        match self {
            Self::Jpeg(bytes) => Some(bytes),
            Self::H264 { .. } => tokio::task::spawn_blocking(move || self.jpeg())
                .await
                .ok()
                .flatten(),
        }
    }

    pub(super) async fn sample(self) -> Option<Bytes> {
        self.limited(&PLAYBACK).await
    }

    async fn limited(self, slots: &'static Semaphore) -> Option<Bytes> {
        let Self::H264 { jpeg, .. } = &self else {
            return self.jpeg();
        };
        // Waiters for the same key frame sleep asynchronously, not on blocking workers.
        let guard = jpeg.playback.clone().lock_owned().await;
        if let Some(result) = jpeg.cached.get() {
            return result.clone();
        }
        let permit = slots.acquire().await.ok()?;
        // A disconnected viewer can drop its future, but not cancel blocking work.
        // Keep both guards in the job until the conversion actually finishes.
        tokio::task::spawn_blocking(move || {
            let _guards = (guard, permit);
            self.jpeg()
        })
        .await
        .ok()
        .flatten()
    }
}

/// The SPS and PPS from an `avcC` record in Annex B form, and how many bytes lead each unit.
pub fn parameters(avcc: &[u8]) -> Option<(Bytes, usize)> {
    let length = usize::from(avcc.get(4)? & 0x03) + 1;
    let mut out = Vec::new();
    let mut at = 5;
    for mask in [0x1f, 0xff] {
        let count = avcc.get(at)? & mask;
        at += 1;
        for _ in 0..count {
            let size = usize::from(u16::from_be_bytes([*avcc.get(at)?, *avcc.get(at + 1)?]));
            out.extend_from_slice(b"\0\0\0\x01");
            out.extend_from_slice(avcc.get(at + 2..at + 2 + size)?);
            at += 2 + size;
        }
    }
    Some((out.into(), length))
}

/// A frame's units, each led by its length, led by a start code instead.
fn annex_b(frame: &[u8], length: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(frame.len() + 16);
    let mut at = 0;
    while at < frame.len() {
        let size = frame
            .get(at..at + length)?
            .iter()
            .fold(0_usize, |size, byte| size << 8 | usize::from(*byte));
        out.extend_from_slice(b"\0\0\0\x01");
        out.extend_from_slice(frame.get(at + length..at + length + size)?);
        at += length + size;
    }
    Some(out)
}

/// The first picture in an Annex B stream, as a JPEG.
fn decoded(stream: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = Decoder::new().ok()?;
    let picture = match decoder.decode(stream).ok()? {
        Some(picture) => picture,
        None => decoder.flush_remaining().ok()?.into_iter().next()?,
    };
    let (width, height) = picture.dimensions();
    if width == 0 || height == 0 || width > LARGEST || height > LARGEST {
        return None;
    }
    let mut rgb = vec![0; width * height * 3];
    picture.write_rgb8(&mut rgb);
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, QUALITY)
        .encode(
            &rgb,
            u16::try_from(width).ok()?,
            u16::try_from(height).ok()?,
            jpeg_encoder::ColorType::Rgb,
        )
        .ok()?;
    Some(jpeg)
}

#[cfg(test)]
mod tests {
    use openh264::encoder::Encoder;
    use openh264::formats::YUVBuffer;

    use super::*;

    /// A gray frame `width` by `height`, encoded, split into its NAL units.
    fn encoded(width: usize, height: usize) -> Vec<Vec<u8>> {
        let mut rgb = vec![0_u8; width * height * 3];
        rgb.iter_mut().for_each(|byte| *byte = 0x80);
        let yuv =
            YUVBuffer::from_rgb8_source(openh264::formats::RgbSliceU8::new(&rgb, (width, height)));
        let stream = Encoder::new().unwrap().encode(&yuv).unwrap().to_vec();
        openh264::nal_units(&stream)
            .map(|unit| {
                unit.strip_prefix(b"\0\0\0\x01")
                    .or(unit.strip_prefix(b"\0\0\x01"))
                    .unwrap()
                    .to_vec()
            })
            .collect()
    }

    /// The units as a camera sends them over RTSP: an `avcC` record for the SPS and PPS, and the
    /// rest led by 4-byte lengths.
    fn as_sent(units: &[Vec<u8>]) -> (Vec<u8>, Vec<u8>) {
        let kind = |unit: &Vec<u8>| unit[0] & 0x1f;
        let sps: Vec<_> = units.iter().filter(|unit| kind(unit) == 7).collect();
        let pps: Vec<_> = units.iter().filter(|unit| kind(unit) == 8).collect();
        let mut avcc = vec![
            1,
            sps[0][1],
            sps[0][2],
            sps[0][3],
            0xff,
            0xe0 | sps.len() as u8,
        ];
        for unit in sps {
            avcc.extend_from_slice(&(unit.len() as u16).to_be_bytes());
            avcc.extend_from_slice(unit);
        }
        avcc.push(pps.len() as u8);
        for unit in pps {
            avcc.extend_from_slice(&(unit.len() as u16).to_be_bytes());
            avcc.extend_from_slice(unit);
        }
        let mut frame = Vec::new();
        for unit in units.iter().filter(|unit| !matches!(kind(unit), 7 | 8)) {
            frame.extend_from_slice(&(unit.len() as u32).to_be_bytes());
            frame.extend_from_slice(unit);
        }
        (avcc, frame)
    }

    fn key_frame() -> Still {
        let (avcc, frame) = as_sent(&encoded(64, 48));
        let (parameters, length) = parameters(&avcc).unwrap();
        assert_eq!(length, 4);
        Still::H264 {
            parameters,
            length,
            frame: frame.into(),
            jpeg: Arc::default(),
        }
    }

    #[tokio::test]
    async fn playback_waits_off_the_worker_pool_and_reuses_the_first_viewers_result() {
        static SLOTS: Semaphore = Semaphore::const_new(0);
        let frame = key_frame();
        let mut first = Box::pin(frame.clone().limited(&SLOTS));
        let mut second = Box::pin(frame.limited(&SLOTS));
        assert!(futures::poll!(&mut first).is_pending());
        assert!(futures::poll!(&mut second).is_pending());
        // Even a different, uncached frame can supply a snapshot under contention.
        assert!(key_frame().picture().await.is_some());
        SLOTS.add_permits(1);
        let jpeg = first.await.unwrap();
        let _occupied = SLOTS.try_acquire().unwrap();
        // A cached frame needs neither a worker nor another permit.
        let cached = tokio::time::timeout(std::time::Duration::from_secs(1), second)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(jpeg.as_ptr(), cached.as_ptr());
    }

    #[test]
    fn an_h264_key_frame_as_a_camera_sends_it_becomes_a_jpeg_of_its_size() {
        let still = key_frame();
        let jpeg = still.jpeg().unwrap();
        assert_eq!(jpeg.as_ptr(), still.clone().jpeg().unwrap().as_ptr());
        assert!(jpeg.starts_with(b"\xff\xd8\xff"));
        // The frame header (SOF0) carries the height, then the width.
        let at = jpeg
            .windows(2)
            .position(|pair| pair == b"\xff\xc0")
            .unwrap();
        assert_eq!(&jpeg[at + 5..at + 9], &[0, 48, 0, 64]);
    }

    #[test]
    fn a_jpeg_is_passed_on_and_a_broken_frame_is_not_a_picture() {
        let jpeg = Bytes::from_static(b"\xff\xd8\xff\xe0 jpeg");
        assert_eq!(Still::Jpeg(jpeg.clone()).jpeg(), Some(jpeg));
        let (avcc, mut frame) = as_sent(&encoded(64, 48));
        frame.truncate(frame.len() / 2);
        let (parameters, length) = parameters(&avcc).unwrap();
        let broken = Still::H264 {
            parameters,
            length,
            frame: frame.into(),
            jpeg: Arc::default(),
        };
        assert_eq!(broken.jpeg(), None);
        assert_eq!(super::parameters(&[1, 2, 3]), None);
    }
}
