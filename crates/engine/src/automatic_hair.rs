//! Small coloured band between dark hair above and below the crown.
use image::RgbImage;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Tie {
    Red,
    Blue,
}

fn color([r, g, b]: [u8; 3]) -> Option<Tie> {
    if r >= 86 && r.saturating_sub(g) > 52 && r.saturating_sub(b) > 43 {
        Some(Tie::Red)
    } else if b >= 92 && b.saturating_sub(r) > 52 && b.saturating_sub(g) > 32 {
        Some(Tie::Blue)
    } else {
        None
    }
}

impl Tie {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Blue => "blue",
        }
    }

    // Other views can show a tilted tie and a slight vertical shift.
    pub(super) fn visible(self, im: &RgbImage, top: u32, height: u32) -> bool {
        let mut hits = 0;
        for dy in 0..70 {
            for x in 330..670 {
                if color(
                    im.get_pixel(x * im.width() / 1000, top + dy * height / 1000)
                        .0,
                ) == Some(self)
                {
                    hits += 1;
                    if hits >= 32 {
                        return true;
                    }
                }
            }
        }
        false
    }
}

pub(super) fn detect(im: &RgbImage, top: u32, height: u32) -> Option<Tie> {
    let sample = |x: u32, y: u32| {
        im.get_pixel(x * im.width() / 1000, top + y * height / 1000)
            .0
    };
    let dark = |p: [u8; 3]| p.iter().all(|&v| v < 100);
    let mut found = None;
    let mut left = 600;
    let mut right = 400;
    let mut first = 50;
    let mut last = 0;
    let mut count = 0;
    for y in 6..50 {
        for x in 400..600 {
            let Some(tie) = color(sample(x, y)) else {
                continue;
            };
            if found.is_some_and(|old| old != tie) {
                return None;
            }
            found = Some(tie);
            left = left.min(x);
            right = right.max(x);
            first = first.min(y);
            last = last.max(y);
            count += 1;
        }
    }
    let tie = found?;
    let width = right - left + 1;
    let depth = last - first + 1;
    if !(16..=78).contains(&width)
        || !(3..=18).contains(&depth)
        || width < 2 * depth
        || first < 10
        || count * 3 < width * depth
        || (left + right).abs_diff(1000) > 110
    {
        return None;
    }
    let enclosed = (left..=right)
        .filter(|&x| dark(sample(x, first - 6)) && dark(sample(x, last + 7)))
        .count();
    (enclosed * 4 >= width as usize * 3).then_some(tie)
}

#[test]
fn narrow_coloured_band_requires_a_dark_crown() {
    use image::Rgb;
    let sample = |band, background| {
        RgbImage::from_fn(500, 700, |x, y| {
            if (239..261).contains(&x) && (48..53).contains(&y) {
                Rgb(band)
            } else {
                Rgb(background)
            }
        })
    };
    let red = sample([181, 24, 37], [31; 3]);
    let blue = sample([19, 41, 171], [31; 3]);
    assert_eq!(detect(&red, 30, 640), Some(Tie::Red));
    assert_eq!(detect(&blue, 30, 640), Some(Tie::Blue));
    assert!(Tie::Red.visible(&red, 30, 640));
    assert!(!Tie::Red.visible(&blue, 30, 640));
    assert!(detect(&sample([181, 24, 37], [231; 3]), 30, 640).is_none());
    assert!(detect(&sample([31; 3], [31; 3]), 30, 640).is_none());
}
