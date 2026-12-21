//! Detect a pair of opaque grey lenses, not clear glasses or visible eyes.
//! All coordinates are thousandths of the same crop used by the compositor.
use gameart_studio::{FaceMask, PortraitCrop};
use image::RgbImage;

// The reference lenses stay intact outside the mouth mask, but a second
// rim can appear inside it. Check new dark strokes on both upper cheeks.
pub(super) fn extra_rim(frame: &RgbImage, out: &RgbImage, mask: FaceMask) -> bool {
    let (w, h) = out.dimensions();
    let mut dark = [0u64; 2];
    let mut area = 0u64;
    let mid = mask.cx * w / 1000;
    for y in (mask.cy - mask.ry * 3 / 4) * h / 1000..(mask.cy - mask.ry / 10) * h / 1000 {
        for x in (mask.cx - mask.rx * 3 / 4) * w / 1000..(mask.cx + mask.rx * 3 / 4) * w / 1000 {
            // An open mouth or a nose shadow can extend up the centre.
            if x.abs_diff(mid) < mask.rx * w / 3000 {
                continue;
            }
            area += 1;
            if out.get_pixel(x, y).0.iter().all(|&v| v < 95)
                && frame.get_pixel(x, y).0.iter().any(|&v| v > 140)
            {
                dark[usize::from(x >= mid)] += 1;
            }
        }
    }
    (dark[0] + dark[1]) * 100 > area * 15 && dark.iter().all(|&n| n > area / 100)
}

#[test]
fn duplicate_goggle_rim_requires_new_marks_on_both_cheeks() {
    let mask = FaceMask {
        cx: 500,
        cy: 470,
        rx: 116,
        ry: 73,
    };
    let face = RgbImage::from_pixel(500, 500, image::Rgb([210, 180, 140]));
    let draw = |end| {
        RgbImage::from_fn(500, 500, |x, y| {
            if (216..223).contains(&y) && (212..end).contains(&x) || (238..251).contains(&y) {
                image::Rgb([22; 3])
            } else {
                *face.get_pixel(x, y)
            }
        })
    };
    assert!(!extra_rim(&face, &draw(250), mask));
    assert!(extra_rim(&face, &draw(288), mask));
    assert!(!extra_rim(&draw(288), &draw(288), mask));
    let mut surprised = face.clone();
    for x in 233..267 {
        for y in 218..250 {
            surprised.put_pixel(x, y, image::Rgb([30; 3]));
        }
    }
    assert!(!extra_rim(&face, &surprised, mask));
}

pub(super) fn mouth_mask(im: &RgbImage, crop: PortraitCrop) -> Option<FaceMask> {
    let pixel = |x: u32, y: u32| {
        im.get_pixel(crop.x + x * crop.size / 1000, crop.y + y * crop.size / 1000)
            .0
    };
    let lens = |x: u32, y: u32| {
        let mut neutral = 0;
        for j in 0..=6 {
            for i in 0..=6 {
                let rgb = pixel(x + i * 7 - 21, y + j * 7 - 21);
                let low = *rgb.iter().min().unwrap();
                let high = *rgb.iter().max().unwrap();
                if low >= 72 && high <= 252 && high - low <= 22 {
                    neutral += 1;
                }
            }
        }
        if neutral < 40 {
            return None;
        }
        let mut rim = 0;
        for (u, v) in [
            (10, 0),
            (7, 7),
            (0, 10),
            (-7, 7),
            (-10, 0),
            (-7, -7),
            (0, -10),
            (7, -7),
        ] {
            if (31..=75).step_by(3).any(|r| {
                let rgb = pixel(
                    (x as i32 + r * u / 10) as u32,
                    (y as i32 + r * v / 10) as u32,
                );
                rgb.iter().all(|&c| c < 85)
            }) {
                rim += 1;
            }
        }
        (rim >= 6).then_some(neutral + rim * 3)
    };
    let mut best = None;
    // Silver bangs high above the eyes can look like a pair of lenses.
    for y in (260..=355).step_by(5) {
        for x in (400..=470).step_by(5) {
            let Some(left) = lens(x, y) else { continue };
            for right_x in (x + 100..=x + 170).step_by(5) {
                if let Some(right) = lens(right_x, y) {
                    let score = left + right;
                    if best.is_none_or(|(old, _, _)| score > old) {
                        best = Some((score, (x + right_x) / 2, y));
                    }
                }
            }
        }
    }
    best.map(|(_, cx, y)| FaceMask {
        cx,
        cy: y + 149,
        rx: 116,
        ry: 73,
    })
}

#[test]
fn only_paired_opaque_lenses_move_the_edit_region_below_the_rims() {
    use image::Rgb;
    let crop = PortraitCrop {
        x: 70,
        y: 40,
        size: 400,
    };
    let sample = |second: bool, opaque: bool, rims: bool, center_y: i32| {
        let im = RgbImage::from_fn(520, 500, |x, y| {
            for cx in [244i32, 296] {
                if !second && cx == 296 {
                    continue;
                }
                let d = (x as i32 - cx).pow(2) + (y as i32 - center_y).pow(2);
                if rims && (15 * 15..=19 * 19).contains(&d) {
                    return Rgb([23; 3]);
                }
                if opaque && d < 15 * 15 {
                    return Rgb([151, 154, 158]);
                }
            }
            Rgb([234, 187, 143])
        });
        mouth_mask(&im, crop)
    };
    assert!(sample(false, true, true, 152).is_none());
    assert!(sample(true, false, true, 152).is_none());
    assert!(sample(true, true, false, 152).is_none());
    assert!(sample(true, true, true, 133).is_none());
    let mask = sample(true, true, true, 152).unwrap();
    assert!(mask.valid());
    assert!(mask.cx.abs_diff(500) < 10);
    assert!(mask.cy - mask.ry > 328 && mask.cy - mask.ry < 390);
}

#[test]
fn oversized_reflective_lenses_keep_the_lower_rim_outside_the_edit() {
    use image::Rgb;
    let crop = PortraitCrop {
        x: 0,
        y: 0,
        size: 500,
    };
    let im = RgbImage::from_fn(500, 500, |x, y| {
        for cx in [210i32, 290] {
            let dx = x as i32 - cx;
            let dy = y as i32 - 170;
            let d = dx * dx + dy * dy;
            if (29 * 29..=34 * 34).contains(&d) {
                return Rgb([16; 3]);
            }
            if d < 29 * 29 {
                return Rgb(if (dx + dy).abs() < 3 {
                    [247; 3]
                } else {
                    [156; 3]
                });
            }
        }
        Rgb([216, 174, 150])
    });
    let m = mouth_mask(&im, crop).unwrap();
    assert!(m.valid());
    for x in [420u32, 580] {
        let dx = (x as f64 - m.cx as f64) / m.rx as f64;
        let dy = (408. - m.cy as f64) / m.ry as f64;
        assert!(dx * dx + dy * dy >= 1.);
    }
}
