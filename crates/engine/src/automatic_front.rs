//! Front-to-front comparison only. Allow small shifts in seams and outlines,
//! but flag concentrated areas of missing or newly introduced colours.
use image::{RgbImage, imageops};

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
