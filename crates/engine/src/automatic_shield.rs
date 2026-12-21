//! Large blue shield with a gold boss, observed at forearm height.
use image::{RgbImage, imageops};

#[test]
fn shield_requires_gold_center_and_follows_anatomical_side() {
    let draw = |center: i32, gold: bool| {
        RgbImage::from_fn(160, 234, |x, y| {
            let distance = (x as i32 - center).pow(2) + (y as i32 - 102).pow(2);
            image::Rgb(if gold && distance < 36 {
                [235, 176, 60]
            } else if distance < 625 {
                [34, 80, 170]
            } else {
                [249; 3]
            })
        })
    };
    let front = draw(116, true);
    assert!(left_arm(&front));
    assert!(!left_arm(&draw(116, false)));
    assert!(!visible(&front, false, true));
    assert!(visible(&imageops::flip_horizontal(&front), false, true));
    assert!(visible(&draw(80, true), true, false));
    assert!(!visible(&draw(80, false), true, false));
}

fn present(im: &RgbImage, start: u32, end: u32) -> bool {
    let blue = |x, y| {
        let [r, g, b] = im.get_pixel(x, y).0;
        b > 85 && b.saturating_sub(r) > 50 && b.saturating_sub(g) > 23
    };
    let mut count = 0;
    let mut left = end;
    let mut right = start;
    let mut first = 155;
    let mut last = 0;
    for y in 56..155 {
        for x in start..end {
            if blue(x, y) {
                count += 1;
                left = left.min(x);
                right = right.max(x);
                first = first.min(y);
                last = last.max(y);
            }
        }
    }
    if count < 550 || !(39..=94).contains(&(last - first)) || !(18..=90).contains(&(right - left)) {
        return false;
    }
    let cx = (left + right) / 2;
    let cy = (first + last) / 2;
    let mut gold = 0;
    for y in cy - 9..=cy + 9 {
        for x in cx - 9..=cx + 9 {
            let [r, g, b] = im.get_pixel(x, y).0;
            if r > 140 && g > 90 && r.saturating_sub(b) > 55 && g.saturating_sub(b) > 20 {
                gold += 1;
            }
        }
    }
    gold >= 15
        && (first..cy).filter(|&y| blue(cx, y)).count() >= 6
        && (cy..last).filter(|&y| blue(cx, y)).count() >= 6
}

pub(super) fn left_arm(im: &RgbImage) -> bool {
    let small = imageops::thumbnail(im, 160, 234);
    present(&small, 88, 155) && !present(&small, 5, 72)
}

pub(super) fn visible(im: &RgbImage, profile: bool, rear: bool) -> bool {
    let small = imageops::thumbnail(im, 160, 234);
    if profile {
        present(&small, 25, 135)
    } else if rear {
        present(&small, 5, 72)
    } else {
        present(&small, 88, 155)
    }
}
