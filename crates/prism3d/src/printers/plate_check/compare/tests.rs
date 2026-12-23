use super::*;
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

const AREA: Area = Area([[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]]);

fn scene(offset: u8, width: u32, change: impl Fn(u32, u32) -> bool) -> Vec<u8> {
    let image = RgbImage::from_fn(width, 200, |x, y| {
        if change(x, y) {
            Rgb([240, 70, 20])
        } else {
            Rgb([60 + offset + (y / 4) as u8; 3])
        }
    });
    let mut jpeg = vec![];
    JpegEncoder::new_with_quality(&mut jpeg, 92)
        .encode_image(&image)
        .unwrap();
    jpeg
}

fn reference(offset: u8) -> Reference {
    Reference {
        id: Uuid::new_v4(),
        name: "Empty".into(),
        image: scene(offset, 320, |_, _| false),
    }
}

#[test]
fn a_small_scrap_inside_matters_but_motion_outside_and_moderate_exposure_changes_do_not() {
    let empty = [reference(0)];
    let outside = scene(21, 320, |x, _| x < 16);
    assert_eq!(assess(&outside, &empty, AREA).verdict, PlateAdvisory::Match);
    let scrap = scene(20, 320, |x, y| {
        (128..195).contains(&x) && (55..59).contains(&y)
    });
    let check = assess(&scrap, &empty, AREA);
    assert_eq!(check.verdict, PlateAdvisory::Change);
    assert!(check.marks.contains(&(28 * WIDTH + 80)));
}

#[test]
fn chooses_the_closest_usable_reference_and_rejects_an_unrecognizable_view() {
    let mut other = reference(0);
    other.image = scene(0, 320, |x, _| x > 250);
    let refs = [other, reference(65)];
    let now = scene(19, 320, |_, _| false);
    assert_eq!(assess(&now, &refs, AREA).reference_id, Some(refs[1].id));
    let moved = scene(0, 320, |x, _| x > 112);
    assert_eq!(
        assess(&moved, &refs, AREA).verdict,
        PlateAdvisory::Alignment
    );
    let tall = scene(0, 200, |_, _| false);
    assert_eq!(
        assess(&tall, &refs, AREA).verdict,
        PlateAdvisory::Proportions
    );
    assert_eq!(
        assess(&now, &[reference(90)], AREA).verdict,
        PlateAdvisory::Lighting
    );
}

#[test]
fn a_compact_scrap_and_a_low_contrast_part_are_not_empty() {
    let refs = [reference(0)];
    let compact = scene(0, 320, |x, y| {
        (120..128).contains(&x) && (92..100).contains(&y)
    });
    assert_eq!(assess(&compact, &refs, AREA).verdict, PlateAdvisory::Change);
    let part = RgbImage::from_fn(320, 200, |x, y| {
        let raised = (90..230).contains(&x) && (60..125).contains(&y);
        Rgb([60 + (y / 4) as u8 + if raised { 25 } else { 0 }; 3])
    });
    let mut jpeg = vec![];
    JpegEncoder::new_with_quality(&mut jpeg, 92)
        .encode_image(&part)
        .unwrap();
    assert_eq!(assess(&jpeg, &refs, AREA).verdict, PlateAdvisory::Change);
}

#[test]
fn the_closest_reference_wins_even_if_neither_passes_the_change_threshold() {
    let refs = [reference(20), reference(0)];
    let now = scene(0, 320, |_, _| false);
    assert_eq!(assess(&now, &refs, AREA).reference_id, Some(refs[1].id));
}

#[test]
fn a_changed_cell_at_a_row_boundary_does_not_touch_the_opposite_edge() {
    let mut mask = vec![false; WIDTH * HEIGHT];
    mask[WIDTH - 2..=WIDTH].fill(true);
    assert!(!clustered(&mask, WIDTH - 1));
}
