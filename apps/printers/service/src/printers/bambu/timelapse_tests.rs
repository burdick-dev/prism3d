use super::*;

fn clip(name: &str, size: u64) -> Recording {
    Recording {
        name: name.to_owned(),
        size,
        modified: None,
    }
}

#[test]
fn mlsd_uses_only_regular_clips_and_converts_modify_from_utc() {
    let listing = concat!(
        "type=cdir; .\r\n",
        "type=pdir; ..\r\n",
        "type=dir;size=12; folder.avi\r\n",
        "type=OS.unix=slink;size=2; link.mp4\r\n",
        "type=file; thumbnail.jpg\r\n",
        "type=file;size=12; ../outside.avi\r\n",
        "type=file;size=12;  leading.mp4\r\n",
        "type=file;size=0; empty.avi\r\n",
        "type=file;size=134217729; huge.avi\r\n",
        "SiZe=134217728;Modify=20240101000001.123;Type=File;Perm=r; timelapse_2024-01-01_00-00-01.AVI\r\n",
        "type=file;size=17;modify=20230229010101; 20230229_010101.mp4\r\n",
        "type=file;size=42; 20240415-143200.MP4\r\n",
    );
    assert_eq!(
        parse(Listing::Mlsd, listing).unwrap(),
        [
            Recording {
                modified: Some(1_704_067_201),
                ..clip("timelapse_2024-01-01_00-00-01.AVI", MAX_BYTES)
            },
            clip("20230229_010101.mp4", 17),
            clip("20240415-143200.MP4", 42),
        ]
    );
    for time in ["20240101", "20240101000000.", "20240101000000.12Z"] {
        assert_eq!(utc_seconds(time), None);
    }
}

#[test]
fn list_never_invents_a_timezone_or_takes_the_last_word_of_a_path() {
    let listing = concat!(
        "total 4\n",
        "drwxr-xr-x 2 root root 4096 Feb  4  2025 thumb.avi\n",
        "lrwxrwxrwx 1 root root   12 Feb  4 17:03 link -> file.avi\n",
        "-rw-r--r-- 1 root root   13 Feb  4 17:03 other clip.mp4\n",
        "-rw-r--r-- 1 root root   14 Feb  4 17:03 clip.mp4 \n",
        "-rw-r--r-- 1 root root   15 Feb  4 17:03 thumb.jpg\n",
        "-rw-r--r-- 1 1000 1000  123 Feb  4 17:03 timelapse_2025-02-04_17-03-30.avi\n",
        "-rwxrwxrwx 1 root root  456 Feb  5  2025 20250205_010203.mp4\n",
    );
    assert_eq!(
        parse(Listing::List, listing).unwrap(),
        [
            clip("timelapse_2025-02-04_17-03-30.avi", 123),
            clip("20250205_010203.mp4", 456),
        ]
    );
}

#[test]
fn a_partial_or_ambiguous_snapshot_is_not_a_baseline() {
    let valid = "type=file;size=42; a.avi\r\n";
    for tail in [
        "type=file;size=25; b.avi",
        "type=file;size=25; b\r.avi\n",
        "type=file;size=25; b\0.avi\n",
        "type=file;size=3; A.AVI\n",
        "type=dir;type=file;size=2; b.mp4\n",
        "type=file;size=2;size=3; b.mp4\n",
        "type=file;size=unknown; b.mp4\n",
        "type=file; b.avi\n",
        "unreadable\n",
    ] {
        assert!(parse(Listing::Mlsd, &format!("{valid}{tail}")).is_err());
    }
    for line in ["unreadable\n", "-rw-r--r-- 1 root root 123\n"] {
        assert!(parse(Listing::List, line).is_err());
    }
    assert_eq!(parse(Listing::Mlsd, "").unwrap(), []);
    let full = "type=dir; thumbnails\n".repeat(MAX_ENTRIES);
    assert_eq!(parse(Listing::Mlsd, &full).unwrap(), []);
    assert!(parse(Listing::Mlsd, &(full + valid)).is_err());
}

#[test]
fn candidates_are_safe_new_names_not_an_attempt_to_guess_the_job() {
    let first = clip("timelapse_2026-02-01_10-45-13.avi", 3);
    let second = clip("20260201104631.mp4", MAX_BYTES);
    let before = [clip("previous.avi", 3)];
    let mut after = vec![
        clip("PREVIOUS.avi", 4),
        first.clone(),
        clip("oversize.avi", MAX_BYTES + 1),
        clip("empty.mp4", 0),
        second.clone(),
    ];
    for name in [
        "missing_extension",
        ".mp4",
        "-flag.mp4",
        "bad.avi.mp4",
        "../bad.mp4",
        "bad\\path.mp4",
        "/timelapse/clip.avi",
        "clip%2f.avi",
        "x\r\nQUIT.avi",
        "not_video.jpg",
        &format!("{}.avi", "x".repeat(252)),
    ] {
        after.push(clip(name, 3));
    }
    assert_eq!(new_recordings(&before, &after), [first, second]);
}
