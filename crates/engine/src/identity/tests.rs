use super::*;
use image::Rgb;

const FACE: PortraitCrop = PortraitCrop {
    x: 80,
    y: 20,
    size: 120,
};

#[test]
fn expression_only_replaces_eyes_and_mouth_on_resized_figure() {
    let source = figure(FACE, false, 111);
    let generated = RgbImage::from_pixel(512, 512, Rgb([0; 3]));
    let mut result = expression(&source, &generated, FACE, 560, 768).unwrap();
    let reference = imageops::resize(&source, 560, 768, imageops::FilterType::Lanczos3);
    assert_eq!(result.dimensions(), (560, 768));
    let mut exterior = 0;
    for (x, y, pixel) in result.enumerate_pixels() {
        // Independent mask calculation for the doubled 120px crop, offset
        // (160,40) with a 120 by 144 px ellipse over the facial features.
        let dx = (f64::from(x) + 0.5 - 280.) / 60.;
        let dy = (f64::from(y) + 0.5 - 184.) / 72.;
        if dx.hypot(dy) >= 1. {
            assert_eq!(pixel, reference.get_pixel(x, y));
            exterior += 1;
        }
    }
    // A lifted brow at 42% of crop height must still be inside the solid area.
    assert_eq!(result.get_pixel(260, 141), &Rgb([0; 3]));
    assert_eq!(result.get_pixel(280, 229), &Rgb([0; 3]));
    let stats = expression_stats(&source, &result, FACE).unwrap();
    assert!(stats.issue.is_none(), "{stats:?}");
    assert_eq!(stats.exterior, exterior);
    assert!(stats.changed > 500);
    assert_eq!(stats.altered, 0);
    result.get_pixel_mut(280, 700)[0] ^= 1;
    let bad = expression_stats(&source, &result, FACE).unwrap();
    assert_eq!(bad.altered, 1);
    assert!(bad.issue.is_some());
    let same = expression_stats(&source, &source, FACE).unwrap();
    assert_eq!(same.changed, 0);
    assert!(same.issue.is_some());
    assert!(expression(&source, &generated, FACE, u32::MAX, 768).is_err());
}

fn figure(region: PortraitCrop, other: bool, shirt: u8) -> RgbImage {
    RgbImage::from_fn(280, 384, |x, y| {
        let x = ((x as i32 - region.x as i32) * 100 / region.size as i32 - 50).abs();
        let y = (y as i32 - region.y as i32) * 100 / region.size as i32;
        if (y - 48).pow(2) + x * x < 43 * 43 {
            if y < (if other { 20 } else { 32 }) || x > 29 {
                if other {
                    Rgb([230, 190, 128])
                } else {
                    Rgb([60, 48, 39])
                }
            } else if ((48..56).contains(&y) && (10..17).contains(&x))
                || ((71..74).contains(&y) && x < 11)
            {
                Rgb([13, 16, 25])
            } else {
                Rgb([228, 182, 140])
            }
        } else if y >= 94 && x < 65 {
            Rgb([60, shirt, 100])
        } else {
            Rgb([244; 3])
        }
    })
}

#[test]
fn moved_and_scaled_head_is_found_even_when_the_outfit_changes() {
    let source = figure(FACE, false, 110);
    let moved = PortraitCrop {
        x: 35,
        y: 48,
        size: 105,
    };
    let output = figure(moved, false, 216);
    let matched = compare(&source, &output, FACE).unwrap();
    assert!(matched.issue.is_none(), "{matched:?}");
    assert!(matched.located.x.abs_diff(moved.x) <= 3, "{matched:?}");
    assert!(matched.located.y.abs_diff(moved.y) <= 3, "{matched:?}");
    assert!(
        matched.located.size.abs_diff(moved.size) <= 5,
        "{matched:?}"
    );
    let other = figure(moved, true, 110);
    let mismatch = compare(&source, &other, FACE).unwrap();
    assert!(mismatch.issue.is_some(), "{mismatch:?}");
}

#[test]
fn flat_or_invalid_samples_do_not_pass() {
    let blank = RgbImage::from_pixel(256, 256, Rgb([236; 3]));
    assert!(compare(&blank, &blank, FACE).unwrap().issue.is_some());
    let bad = PortraitCrop {
        x: u32::MAX,
        ..FACE
    };
    assert!(compare(&blank, &blank, bad).is_err());
    assert!(!head_preserved(&blank, &blank, bad));
    assert!(compare(&blank, &RgbImage::new(64, 64), FACE).is_err());
}

#[test]
fn exact_core_is_verified_and_clothes_remain_generated() {
    let source = figure(FACE, false, 110);
    let mut output = figure(FACE, false, 220);
    output.put_pixel(140, 90, Rgb([246; 3]));
    output.put_pixel(80, 90, Rgb([190; 3]));
    assert!(!head_preserved(&source, &output, FACE));
    preserve_head(&source, &mut output, FACE).unwrap();
    assert!(head_preserved(&source, &output, FACE));
    assert_eq!(source.get_pixel(140, 90), output.get_pixel(140, 90));
    assert_eq!(output.get_pixel(80, 90), &Rgb([190; 3]));
    assert_eq!(output.get_pixel(100, 200), &Rgb([60, 220, 100]));
    output.get_pixel_mut(140, 90)[1] ^= 1;
    assert!(!head_preserved(&source, &output, FACE));
}

#[test]
fn avoid_double_heads_and_allow_resolution_reductions() {
    let source = figure(FACE, false, 110);
    let mut moved = figure(PortraitCrop { x: 145, ..FACE }, false, 220);
    let original = moved.clone();
    preserve_head(&source, &mut moved, FACE).unwrap();
    assert_eq!(moved, original);
    assert!(!head_preserved(&source, &moved, FACE));
    let mut reduced = imageops::resize(&source, 210, 288, imageops::FilterType::Triangle);
    preserve_head(&source, &mut reduced, FACE).unwrap();
    assert!(head_preserved(&source, &reduced, FACE));
    let found = compare(&source, &reduced, FACE).unwrap();
    assert!(found.located.fits(210, 288));
    assert!(found.issue.is_none(), "{found:?}");
}

#[test]
fn a_frame_at_the_canvas_edge_has_no_outer_seam() {
    let face = PortraitCrop { x: 0, y: 0, ..FACE };
    let source = figure(face, false, 100);
    let mut output = figure(face, false, 180);
    output.put_pixel(0, 0, Rgb([30; 3]));
    output.put_pixel(119, 60, Rgb([60; 3]));
    preserve_head(&source, &mut output, face).unwrap();
    assert_eq!(output.get_pixel(0, 0), source.get_pixel(0, 0));
    assert_eq!(output.get_pixel(119, 60), &Rgb([60; 3]));
    let check = compare(&source, &output, face).unwrap();
    assert_eq!(check.located, face);
    assert_eq!(check.score, 100);
}

#[test]
fn never_paste_onto_a_different_aspect_or_too_small_target() {
    let source = figure(FACE, false, 110);
    for (width, height) in [(384, 280), (140, 192)] {
        let mut target = imageops::resize(&source, width, height, imageops::FilterType::Triangle);
        let before = target.clone();
        preserve_head(&source, &mut target, FACE).unwrap();
        assert_eq!(target, before);
        assert!(!head_preserved(&source, &target, FACE));
    }
}

#[test]
fn opposite_strand_shifts_remain_connected_in_the_lower_feather() {
    let face = PortraitCrop {
        x: 28,
        y: 24,
        size: 224,
    };
    let strands = |left: u32, right: u32| {
        RgbImage::from_fn(280, 384, |x, _| {
            if x.abs_diff(left) <= 1 || x.abs_diff(right) <= 1 {
                Rgb([15; 3])
            } else {
                Rgb([236; 3])
            }
        })
    };
    let reference = strands(56, 224);
    let mut result = strands(51, 230);
    seam::join(&reference, &mut result, face);
    for y in 230..250 {
        for range in [46..62, 218..236] {
            assert!(
                range.map(|x| result.get_pixel(x, y)[0]).min().unwrap() < 60,
                "gap on row {y}"
            );
        }
    }
    assert!(head_preserved(&reference, &result, face));
    assert_eq!(result.get_pixel(56, 230), &Rgb([15; 3]));
    assert_eq!(result.get_pixel(51, 247), &Rgb([15; 3]));
}

#[test]
fn no_shift_when_a_contour_is_present_on_only_one_side() {
    let source = RgbImage::from_fn(280, 384, |x, _| {
        if x.abs_diff(94) <= 1 {
            Rgb([10; 3])
        } else {
            Rgb([222; 3])
        }
    });
    let mut output = RgbImage::from_pixel(280, 384, Rgb([234; 3]));
    seam::join(&source, &mut output, FACE);
    for y in 130..140 {
        assert!(output.get_pixel(92, y)[0] >= 222);
        assert!(output.get_pixel(96, y)[0] >= 222);
    }
}
