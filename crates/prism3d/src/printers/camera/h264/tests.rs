use super::super::fmp4;
use super::super::pieces::Piece;
use super::super::still::Still;
use super::*;

/// The first picture in the 64×48 baseline clip is SPS, PPS, SEI and IDR.
fn clip() -> Vec<&'static [u8]> {
    let data = include_bytes!("../../../../tests/fixtures/camera.h264");
    openh264::nal_units(data)
        .map(|nal| {
            let bytes = nal.strip_prefix(b"\0\0\x01").unwrap();
            bytes.strip_suffix(&[0]).unwrap_or(bytes)
        })
        .collect()
}

fn aggregate(units: &[&[u8]]) -> Vec<u8> {
    let mut packet = vec![0x78];
    for unit in units {
        packet.extend_from_slice(&u16::try_from(unit.len()).unwrap().to_be_bytes());
        packet.extend_from_slice(unit);
    }
    packet
}

fn sample(units: &[&[u8]]) -> Vec<u8> {
    let mut data = Vec::new();
    for unit in units {
        data.extend_from_slice(&(unit.len() as u32).to_be_bytes());
        data.extend_from_slice(unit);
    }
    data
}

#[test]
fn a_reordered_fragmented_idr_becomes_a_snapshot_and_a_replayable_mp4_across_both_wraps() {
    let nals = clip();
    let mut video = Video::default();
    let feed = Feed::new();
    let timestamp = u32::MAX - 4499;
    let idr = nals[3];
    let start = [&[0x7c, 0x85], &idr[1..201]].concat();
    let middle = [&[0x7c, 5], &idr[201..401]].concat();
    let end = [&[0x7c, 0x45], &idr[401..]].concat();
    let mut send = |seq, marker, bytes: &[u8]| {
        assert!(!video.push(&feed, seq, timestamp, marker, bytes).unwrap());
    };
    send(65533, false, &aggregate(&nals[..3]));
    send(65534, false, &start);
    send(0, true, &end);
    send(0, true, &end); // duplicate in the window
    assert!(feed.still().is_none());
    send(65535, false, &middle);
    send(65535, false, &middle); // late duplicate
    let picture = feed.still().unwrap();
    assert!(picture.jpeg().unwrap().starts_with(b"\xff\xd8\xff"));
    let Still::H264 { frame, length, .. } = picture else {
        panic!("expected an H.264 snapshot");
    };
    assert_eq!(length, 4);
    assert_eq!(frame, sample(&nals[2..4]));
    assert!(!feed.showing());
    assert!(video.push(&feed, 1, 4500, true, nals[4]).unwrap());
    assert!(video.push(&feed, 2, 13500, true, nals[5]).unwrap());
    let (head, _) = feed.subscribe();
    let [
        Piece::Codec(codec),
        Piece::Init(init),
        Piece::Frame {
            bytes: key,
            key: true,
        },
        Piece::Frame {
            bytes: delta,
            key: false,
        },
    ] = head.as_slice()
    else {
        panic!("expected the prelude, IDR and delta");
    };
    let codec: serde_json::Value = serde_json::from_str(codec).unwrap();
    assert_eq!(
        codec,
        serde_json::json!({"codec":"avc1.42C00A", "width":64, "height":48})
    );
    assert_eq!(&init[4..8], b"ftyp");
    assert_eq!(key[..], fmp4::fragment(1, 0, 9000, true, &frame));
    assert_eq!(
        delta[..],
        fmp4::fragment(2, 9000, 9000, false, &sample(&nals[4..5]))
    );
}

#[test]
fn padding_consumes_sequence_numbers_but_cannot_end_a_picture_or_hide_a_gap() {
    let nals = clip();
    let mut video = Video::default();
    let feed = Feed::new();
    let parameters = aggregate(&nals[..2]);
    assert!(!video.push(&feed, 0, 1, false, &parameters).unwrap());
    assert!(!video.push(&feed, 2, 1, true, nals[3]).unwrap());
    assert!(!video.push(&feed, 1, 100, true, &[]).unwrap());
    assert!(feed.still().is_some());
    assert!(video.push(&feed, 3, 2, true, nals[4]).unwrap());

    // Sequence 4 is missing, followed by padding with an unrelated timestamp.
    assert!(!video.push(&feed, 5, 100, false, &[]).unwrap());
    assert!(!video.push(&feed, 6, 3, true, nals[10]).unwrap());
    for seq in 7..=5 + WINDOW {
        assert!(!video.push(&feed, seq, seq.into(), true, nals[4]).unwrap());
    }
    assert_eq!(feed.subscribe().0.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_layer_waits_past_delta_frames_for_a_new_key_frame() {
    let nals = clip();
    let feed = Feed::new();
    let mut video = Video::default();
    let mut send =
        |seq: u16, bytes: &[u8]| video.push(&feed, seq, seq.into(), true, bytes).unwrap();
    assert!(!send(0, &aggregate(&nals[..4])));
    assert!(send(1, nals[4]));
    let mut layer = Box::pin(feed.picture_after(tokio::time::Instant::now()));
    assert!(futures::poll!(&mut layer).is_pending());
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    assert!(send(2, nals[5]));
    assert!(futures::poll!(&mut layer).is_pending());

    assert!(send(3, nals[10]));
    let std::task::Poll::Ready(Some(picture)) = futures::poll!(&mut layer) else {
        panic!("the new key frame must supply a still before its MP4 fragment is sent");
    };
    assert!(picture.jpeg().unwrap().starts_with(b"\xff\xd8\xff"));
    assert!(matches!(picture, Still::H264 { frame, .. } if frame == sample(&nals[10..11])));
}

#[test]
fn a_gap_discards_the_whole_picture_and_dependents_until_the_next_intact_idr() {
    let nals = clip();
    let mut video = Video::default();
    let feed = Feed::new();
    assert!(
        !video
            .push(&feed, 0, 0, true, &aggregate(&nals[..4]))
            .unwrap()
    );
    assert!(video.push(&feed, 1, 1, true, nals[4]).unwrap());
    let first = feed.still().unwrap().jpeg();
    // Lose a slice of a multi-slice IDR. Do not use the surviving, independently
    // decodable slices or treat the marker as proof of a complete picture.
    assert!(!video.push(&feed, 2, 2, false, nals[10]).unwrap());
    assert!(!video.push(&feed, 4, 2, true, nals[10]).unwrap());
    for seq in 5..=4 + WINDOW {
        assert!(!video.push(&feed, seq, seq.into(), true, nals[4]).unwrap());
    }
    assert!(!video.push(&feed, 3, 2, true, nals[10]).unwrap()); // now too late
    assert_eq!(feed.still().unwrap().jpeg(), first);
    assert_eq!(feed.subscribe().0.len(), 3);
    let next = 5 + WINDOW;
    assert!(video.push(&feed, next, 20, true, nals[10]).unwrap());
    assert!(video.push(&feed, next + 1, 21, true, nals[11]).unwrap());
    let (head, _) = feed.subscribe();
    assert_eq!(head.len(), 3);
    let Piece::Frame { bytes, key: true } = &head[2] else {
        panic!("missing recovered key frame");
    };
    assert_eq!(
        bytes[..],
        fmp4::fragment(3, 20, 1, true, &sample(&nals[10..11]))
    );
}

#[test]
fn a_long_run_of_deltas_waits_for_a_fresh_key_frame_for_new_viewers() {
    let nals = clip();
    let feed = Feed::new();
    let mut video = Video::default();
    let mut send =
        |seq: u16, bytes: &[u8]| video.push(&feed, seq, seq.into(), true, bytes).unwrap();
    assert!(!send(0, &aggregate(&nals[..4])));
    for seq in 1..=300 {
        assert!(send(seq, nals[4]));
    }
    assert!(feed.showing());
    assert!(send(301, nals[4]));
    assert!(!feed.showing());
    assert!(!send(303, nals[11]));
    assert!(send(302, nals[10]));
    let (head, _) = feed.subscribe();
    assert!(matches!(
        &head[..],
        [
            Piece::Codec(_),
            Piece::Init(_),
            Piece::Frame { key: true, .. }
        ]
    ));
}

#[test]
fn broken_chains_and_missing_markers_never_publish_the_remaining_slices() {
    let nals = clip();
    let feed = Feed::new();
    let mut video = Video::default();
    for (seq, time, marker, payload) in [
        (0, 0, true, aggregate(&nals[..2]).as_slice()),
        (1, 1, false, &[0x7c, 0x45, 1]), // joined mid-FU
        (2, 1, true, nals[3]),
        (3, 2, false, &[0x7c, 0x85, 1]),
        (4, 2, true, &[0x7c, 0x41, 1]), // changed type
        (5, 3, true, &[0x7c, 0x85, 1]), // marker before FU end
        (6, 4, false, &[0x7c, 0x85, 1]),
        (7, 4, true, nals[3]),  // interrupted FU
        (8, 5, false, nals[3]), // no marker
        (9, 6, true, nals[4]),
    ] {
        assert!(!video.push(&feed, seq, time, marker, payload).unwrap());
    }
    assert!(feed.still().is_none());
    assert!(feed.subscribe().0.is_empty());
    assert!(!video.push(&feed, 10, 7, true, nals[3]).unwrap());
    assert!(video.push(&feed, 11, 8, true, nals[4]).unwrap());
}

/// The codec a viewer is told to decode with.
fn codec(piece: &Piece) -> String {
    let Piece::Codec(json) = piece else {
        panic!("expected the codec");
    };
    let told: serde_json::Value = serde_json::from_str(json).unwrap();
    told["codec"].as_str().unwrap().to_owned()
}

#[test]
fn parameter_changes_wait_for_an_idr_and_replace_the_prelude_and_snapshot_together() {
    let nals = clip();
    let feed = Feed::new();
    let mut video = Video::default();
    let mut send =
        |seq: u16, bytes: &[u8]| video.push(&feed, seq, seq.into(), true, bytes).unwrap();
    assert!(!send(0, nals[3])); // no parameters
    assert!(!send(1, nals[0]));
    assert!(!send(2, nals[1]));
    assert!(!send(3, nals[4])); // no IDR yet
    assert!(!send(4, nals[3]));
    assert!(send(5, &aggregate(&[nals[0], nals[1], nals[4]])));
    assert!(feed.showing()); // repeated parameters didn't reset the prelude
    let mut sps = nals[0].to_vec();
    sps[3] = 11; // a different level
    let mut pps = nals[1].to_vec();
    pps[0] = 0x48; // a different reference priority
    assert!(!send(6, &aggregate(&[&sps, &pps, nals[5]])));
    let (before, _) = feed.subscribe();
    assert_eq!(codec(&before[0]), "avc1.42C00A");
    assert!(send(7, nals[10]));
    let (after, _) = feed.subscribe();
    assert!(matches!(&after[..], [Piece::Codec(_), Piece::Init(_)]));
    assert_eq!(codec(&after[0]), "avc1.42C00B");
    let Still::H264 { parameters, .. } = feed.still().unwrap() else {
        panic!("expected an H.264 snapshot");
    };
    assert!(parameters.ends_with(&pps));
    assert!(feed.still().unwrap().jpeg().is_some());
    assert!(send(8, nals[11]));
    assert!(feed.showing());
}

#[test]
fn malformed_or_unsupported_payloads_stop_without_publishing_a_picture() {
    let nals = clip();
    let bad_sps = aggregate(&[&[0x67, 0], nals[1], nals[3]]);
    let mixed = aggregate(&[nals[3], nals[4]]);
    let late_parameter = aggregate(&[nals[3], nals[1]]);
    for payload in [
        &[0x65][..],
        &[0xe5, 1],
        &[0x79, 1],
        &[0x7c, 0xc5, 1],
        &[0x78, 0],
        &[0x78, 0, 0],
        &[0x78, 0, 2, 0x65],
        &[0x78, 0, 2, 0x78, 1],
        &[0x78, 0, 2, 0xe5, 1],
        &bad_sps,
        &mixed,
        &late_parameter,
    ] {
        let feed = Feed::new();
        let result = Video::default().push(&feed, 0, 0, true, payload);
        assert_eq!(result, Err(Failure::Unsupported));
        assert!(feed.still().is_none());
        assert!(feed.subscribe().0.is_empty());
    }
}

#[test]
fn buffers_are_bounded_even_without_a_marker_or_fragment_end() {
    let feed = Feed::new();
    let huge = vec![0x67; 65536];
    let mut video = Video::default();
    assert_eq!(
        video.push(&feed, 0, 0, false, &huge),
        Err(Failure::Unsupported)
    );
    let mut video = Video::default();
    assert!(!video.push(&feed, 0, 0, false, &[0x65, 1]).unwrap());
    assert_eq!(
        video.push(&feed, 2, 0, false, &huge),
        Err(Failure::Unsupported)
    );
    for fragmented in [false, true] {
        let mut video = Video::default();
        let mut payload = vec![0x65; 65532];
        if fragmented {
            payload[..2].copy_from_slice(&[0x7c, 0x85]);
        }
        for seq in 0..128 {
            assert!(!video.push(&feed, seq, 0, false, &payload).unwrap());
            if fragmented {
                payload[1] = 5;
            }
        }
        assert_eq!(
            video.push(&feed, 128, 0, false, &payload),
            Err(Failure::Unsupported)
        );
    }
}

#[test]
fn backwards_picture_times_are_not_encoded_as_a_long_pause() {
    let nals = clip();
    let feed = Feed::new();
    let mut video = Video::default();
    assert!(
        !video
            .push(&feed, 0, 30, true, &aggregate(&nals[..4]))
            .unwrap()
    );
    assert_eq!(
        video.push(&feed, 1, 20, true, nals[4]),
        Err(Failure::Unsupported)
    );
    assert!(!feed.showing());
}
