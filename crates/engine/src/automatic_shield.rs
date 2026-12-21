//! Large shields with a gold boss, observed at forearm height.
use image::{RgbImage, imageops};

#[derive(Clone, Copy, Debug)]
enum Color {
    Blue,
    Red,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Shield {
    color: Color,
    pub left_arm: bool,
}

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
    let shield = detect(&front).unwrap();
    assert!(shield.left_arm);
    assert!(detect(&draw(116, false)).is_none());
    assert!(!shield.visible(&front, false, true));
    assert!(shield.visible(&imageops::flip_horizontal(&front), false, true));
    assert!(shield.visible(&draw(80, true), true, false));
    assert!(!shield.visible(&draw(80, false), true, false));
    let mut red = imageops::flip_horizontal(&front);
    for p in red.pixels_mut() {
        if p[2] > p[0] {
            *p = image::Rgb([160, 25, 36]);
        }
    }
    let right = detect(&red).unwrap();
    assert!(!right.left_arm);
    assert!(right.visible(&red, false, false));
    assert!(!right.visible(&front, false, true));
    assert!(right.visible(&imageops::flip_horizontal(&red), false, true));
    assert!(right.visible(&draw(80, false), true, false));
}

#[test]
fn narrow_shield_is_distinct_from_lower_belt_cases() {
    let draw = |center: i32| {
        RgbImage::from_fn(160, 234, |x, y| {
            let dx = (x as i32 - 47).abs();
            let dy = (y as i32 - center).abs();
            image::Rgb(if dx < 4 && dy < 5 {
                [235, 175, 60]
            } else if dx <= 7 && dy <= 24 {
                [165, 24, 39]
            } else {
                [249; 3]
            })
        })
    };
    let shield = detect(&draw(90)).unwrap();
    assert!(!shield.left_arm);
    assert!(detect(&draw(125)).is_none());
}

fn present(im: &RgbImage, start: u32, end: u32, color: Color) -> bool {
    let painted = |x, y| {
        let [r, g, b] = im.get_pixel(x, y).0;
        match color {
            Color::Blue => b > 85 && b.saturating_sub(r) > 50 && b.saturating_sub(g) > 23,
            Color::Red => {
                r > 85 && r.saturating_sub(g) > 60 && r.saturating_sub(b) > 42 && g.abs_diff(b) < 32
            }
        }
    };
    let mut count = 0;
    let mut left = end;
    let mut right = start;
    let mut first = 155;
    let mut last = 0;
    for y in 56..155 {
        for x in start..end {
            if painted(x, y) {
                count += 1;
                left = left.min(x);
                right = right.max(x);
                first = first.min(y);
                last = last.max(y);
            }
        }
    }
    if count < 340
        || first > 89
        || !(39..=98).contains(&(last - first))
        || !(13..=90).contains(&(right - left))
    {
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
        && (first..cy).filter(|&y| painted(cx, y)).count() >= 6
        && (cy..last).filter(|&y| painted(cx, y)).count() >= 6
}

pub(super) fn detect(im: &RgbImage) -> Option<Shield> {
    let small = imageops::thumbnail(im, 160, 234);
    let mut found = None;
    for color in [Color::Blue, Color::Red] {
        for (left_arm, start, end) in [(true, 88, 155), (false, 5, 72)] {
            if present(&small, start, end, color) {
                if found.is_some() {
                    return None;
                }
                found = Some(Shield { color, left_arm });
            }
        }
    }
    found
}

impl Shield {
    pub(super) fn color(self) -> &'static str {
        match self.color {
            Color::Red => "red",
            Color::Blue => "blue",
        }
    }
    pub(super) fn equipment(self) -> String {
        let side = if self.left_arm { "left" } else { "right" };
        format!(
            "one {} round shield with the original rim and golden central emblem attached to the {side} forearm",
            self.color()
        )
    }
    pub(super) fn visible(self, im: &RgbImage, profile: bool, rear: bool) -> bool {
        // The far forearm may be completely occluded in a left profile.
        if profile && !self.left_arm {
            return true;
        }
        let small = imageops::thumbnail(im, 160, 234);
        if profile {
            [(25, 135), (25, 95), (65, 135)]
                .into_iter()
                .any(|(a, b)| present(&small, a, b, self.color))
        } else if rear == self.left_arm {
            present(&small, 5, 72, self.color)
        } else {
            present(&small, 88, 155, self.color)
        }
    }
}
