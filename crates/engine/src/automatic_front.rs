//! Compare against the front reference. Allow small shifts in seams and outlines,
//! but flag concentrated areas of missing or newly introduced colours.
use image::{RgbImage, imageops};

// Include the reflected front: rear generation starts from a reflected input.
// Count only subject pixels so empty margins cannot hide a real pose change.
pub(super) fn turn_delta(source: &RgbImage, generated: &RgbImage) -> u32 {
    let a = imageops::thumbnail(source, 132, 192);
    let b = imageops::thumbnail(generated, 132, 192);
    let delta = |flip: bool| {
        let mut total = 0;
        let mut changed = 0;
        for (x, y, p) in a.enumerate_pixels() {
            let q = b.get_pixel(if flip { 131 - x } else { x }, y);
            if (0..3).any(|i| {
                p[i].abs_diff(a.get_pixel(0, 0)[i]) > 55 || q[i].abs_diff(b.get_pixel(0, 0)[i]) > 55
            }) {
                total += 1;
                if (0..3).any(|i| p[i].abs_diff(q[i]) > 40) {
                    changed += 1;
                }
            }
        }
        1000 * changed / total.max(1)
    };
    delta(false).min(delta(true))
}

#[test]
fn unchanged_or_mirrored_front_is_not_a_turn() {
    let subject = |width: u32, color: u8| {
        RgbImage::from_fn(132, 192, |x, y| {
            if (42..42 + width).contains(&x) && (30..158).contains(&y) {
                image::Rgb([color, 80, 90])
            } else {
                image::Rgb([247; 3])
            }
        })
    };
    let front = subject(34, 120);
    assert_eq!(turn_delta(&front, &front), 0);
    assert_eq!(
        turn_delta(&front, &imageops::flip_horizontal(&subject(34, 130))),
        0
    );
    assert!(turn_delta(&front, &subject(14, 120)) > 300);
}

fn mismatch(a: &RgbImage, b: &RgbImage) -> u32 {
    let mut peak = 0;
    for y in (0..192).step_by(6) {
        for x in (0..132).step_by(6) {
            let mut count = 0;
            for j in y..y + 6 {
                for i in x..x + 6 {
                    let p = a.get_pixel(i, j);
                    let similar = |u, v| {
                        let q = b.get_pixel(u, v);
                        (0..3).all(|k| p[k].abs_diff(q[k]) <= 52)
                    };
                    if !similar(i, j)
                        && !(j.saturating_sub(2)..=(j + 2).min(191)).any(|v| {
                            (i.saturating_sub(2)..=(i + 2).min(131)).any(|u| similar(u, v))
                        })
                    {
                        count += 1;
                    }
                }
            }
            peak = peak.max(count);
        }
    }
    peak
}

pub(super) fn difference(source: &RgbImage, generated: &RgbImage) -> u32 {
    let small = |im: &RgbImage| imageops::thumbnail(im, 132, 192);
    let a = small(source);
    let b = small(generated);
    mismatch(&a, &b).max(mismatch(&b, &a))
}

#[test]
fn bright_and_muted_items_are_checked_in_both_directions() {
    let blank = RgbImage::from_pixel(132, 192, image::Rgb([243; 3]));
    for color in [[130, 106, 91], [60, 172, 200]] {
        let draw = |x0: u32| {
            RgbImage::from_fn(132, 192, |x, y| {
                if (x0..x0 + 12).contains(&x) && (90..108).contains(&y) {
                    image::Rgb(color)
                } else {
                    image::Rgb([243; 3])
                }
            })
        };
        let bag = draw(34);
        assert_eq!(difference(&bag, &blank), 36);
        assert_eq!(difference(&blank, &bag), 36);
        assert_eq!(difference(&bag, &draw(36)), 0);
    }
}
