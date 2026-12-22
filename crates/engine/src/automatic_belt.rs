//! Conservative estimates for distinctively coloured hip accessories on plain paper.
use image::RgbImage;

// A narrow dark-brown vertical attachment against light trousers below
// the hand. Sample each edge separately so a mirrored duplicate is visible.
pub(super) fn thigh_cases(im: &RgbImage, top: u32, height: u32) -> [bool; 2] {
    let w = im.width();
    [false, true].map(|right| {
        let mut columns = [0u32; 100];
        for row in 118..140 {
            let y = top + height * row / 200;
            let sample = |i: u32| {
                let x = w * i / 200;
                im.get_pixel(if right { w - 1 - x } else { x }, y).0
            };
            let brown = |[r, g, b]: [u8; 3]| {
                (50..155).contains(&r)
                    && r.saturating_sub(g) >= 16
                    && g.saturating_sub(b) >= 4
                    && r.saturating_sub(b) < 90
            };
            for i in 64..86 {
                if !brown(sample(i)) {
                    continue;
                }
                let [r, g, b] = sample(i + 10);
                if r > 155 && g > 140 && b > 115 && r.abs_diff(b) < 85 {
                    columns[i as usize] += 1;
                }
            }
        }
        columns.iter().filter(|&&n| n >= 9).count() >= 2 || columns.iter().any(|&n| n >= 10)
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Belt {
    color: &'static str,
    // Wearer's own left and right as seen from the front.
    left: Option<Spot>,
    right: Option<Spot>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Spot {
    bounds: Option<[u32; 4]>,
    area: u32,
    // Distances from centre line and top in 1/200 units.
    dx: u32,
    y: u32,
}

impl Spot {
    fn observed(self, threshold: u32) -> Option<Self> {
        (self.area >= threshold).then_some(self)
    }
    fn consistent(a: Option<Self>, b: Option<Self>, rear: bool) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                let delta = if rear { 14 } else { 8 };
                (a.dx / a.area).abs_diff(b.dx / b.area) <= delta
                    && (a.y / a.area).abs_diff(b.y / b.area) <= 8
                    && a.area.max(b.area) <= a.area.min(b.area) * if rear { 4 } else { 2 }
            }
            _ => false,
        }
    }
}

impl Belt {
    pub fn detect_output(self, im: &RgbImage, top: u32, height: u32, rear: bool) -> Option<Self> {
        let pair = rear && self.left.is_some() && self.right.is_some();
        detect_with_pair(im, top, height, pair.then_some(self.color))
    }

    // Warm skin shadows can qualify as red even on both hands. Only
    // disambiguate when each smaller spot lies below and outside a pouch.
    fn flanked_by_hands(self, other: Self) -> bool {
        let outside = |pouch: Option<Spot>, hand: Option<Spot>| {
            let (Some(p), Some(h)) = (pouch, hand) else {
                return false;
            };
            h.area * 2 < p.area
                && h.dx / h.area >= (p.dx / p.area + 10).max(36)
                && h.y / h.area >= p.y / p.area + 8
                && h.y / h.area >= 100
        };
        other.color == "red" && outside(self.left, other.left) && outside(self.right, other.right)
    }

    pub fn opposite_case(self, cases: [bool; 2]) -> Option<&'static str> {
        match (self.left.is_some(), self.right.is_some(), cases) {
            (true, false, [true, false]) => Some("right"),
            (false, true, [false, true]) => Some("left"),
            _ => None,
        }
    }
    // Distinguish a compact pouch from scattered colour on clothing.
    pub fn compact_region(self) -> Option<[u32; 4]> {
        let spot = match (self.left, self.right) {
            (Some(a), None) | (None, Some(a)) => a,
            _ => return None,
        };
        let [x, y, last, bottom] = spot.bounds?;
        // Limit isolated warm pixels (e.g. fingertips) beyond the main mass.
        let offset = (spot.dx + spot.area / 2) / spot.area;
        let cx = if self.left.is_some() {
            100 + offset
        } else {
            100 - offset
        };
        let radius = cx.saturating_sub(x).min(last.saturating_sub(cx)) + 1;
        let x = x.max(cx.saturating_sub(radius));
        let last = last.min(cx + radius);
        let cy = (spot.y + spot.area / 2) / spot.area;
        let half = cy.saturating_sub(y).min(bottom.saturating_sub(cy)) + 2;
        let y = y.max(cy.saturating_sub(half));
        let bottom = bottom.min(cy + half);
        let (w, h) = (last - x + 1, bottom - y + 1);
        if !(12..=32).contains(&w) || !(14..=36).contains(&h) || spot.area * 2 < w * h {
            return None;
        }
        Some([x, y, last, bottom])
    }

    // Compare warm metal highlights inside the two coloured pouches.
    // Their positions can differ by a few pixels after a view change.
    pub fn gold_pair(self, im: &RgbImage, top: u32, height: u32) -> bool {
        let (Some(left), Some(right)) = (self.left, self.right) else {
            return false;
        };
        [left, right].into_iter().all(|spot| {
            let Some([x, y, last, bottom]) = spot.bounds else {
                return false;
            };
            let mut gold = 0;
            for v in (y + 2) * 3..bottom.saturating_sub(1) * 3 {
                for u in (x + 1) * 3..last * 3 {
                    let [r, g, b] = im.get_pixel(im.width() * u / 600, top + height * v / 600).0;
                    if r > 135 && g > 105 && r >= g && r - g < 60 && g.saturating_sub(b) > 40 {
                        gold += 1;
                    }
                }
            }
            gold >= 20
        })
    }

    pub fn prompt(self) -> String {
        let placement = match (self.left.is_some(), self.right.is_some()) {
            (true, true) => "two belt attachments, one on each hip",
            (true, false) => "one belt attachment on the left hip",
            _ => "one belt attachment on the right hip",
        };
        format!(
            "{placement}, {} with the same size, outline and fasteners as the reference",
            self.color
        )
    }

    // Only used for a single compact attachment with a reliable side.
    pub fn rear_prompt(self, cases: [bool; 2]) -> (String, String) {
        let (edge, hip) = if self.left.is_some() {
            ("LEFT", "left")
        } else {
            ("RIGHT", "right")
        };
        let equipment = format!("single {} pouch at {hip} hip", self.color);
        if let Some(side) = self.opposite_case(cases) {
            return (
                format!(
                    "Back view of the same person. Keep the single brown tool sheath on the same leg and retain the contrasting {} pouch at the opposite hip.",
                    self.color
                ),
                format!("{equipment}, single brown sheath on {side} thigh"),
            );
        }
        (
            format!(
                "Same full figure from behind. Exactly one {} pouch beside the hand at the {edge} edge of the waist. The other side is plain fabric.",
                self.color
            ),
            equipment,
        )
    }

    pub fn matches(self, actual: Option<Self>, rear: bool) -> bool {
        let expected = if rear {
            Self {
                left: self.right,
                right: self.left,
                ..self
            }
        } else {
            self
        };
        actual.is_some_and(|b| {
            expected.color == b.color
                && Spot::consistent(expected.left, b.left, rear)
                && Spot::consistent(expected.right, b.right, rear)
        })
    }
}

fn pigment([r, g, b]: [u8; 3]) -> Option<usize> {
    if b > 105 && b.saturating_sub(r) > 65 && b.saturating_sub(g) > 40 {
        Some(0)
    } else if r > 85 && r.saturating_sub(g) > 52 && r.saturating_sub(b) > 44 && g.abs_diff(b) < 30 {
        Some(2)
    } else if r > 115 && r.saturating_sub(g) > 64 && r.saturating_sub(b) > 60 {
        if g.saturating_sub(b) > 35 {
            Some(1)
        } else {
            Some(2)
        }
    } else {
        None
    }
}

pub(super) fn detect(im: &RgbImage, top: u32, height: u32) -> Option<Belt> {
    detect_with_pair(im, top, height, None)
}

fn detect_with_pair(
    im: &RgbImage,
    top: u32,
    height: u32,
    expected_pair: Option<&str>,
) -> Option<Belt> {
    // Fixed sampling cost regardless of input resolution. Reject a shirt,
    // trousers or belt spanning the centre in the same colour.
    let mut counts = [[Spot::default(); 3]; 3];
    let sample =
        |x: u32, y: u32| pigment(im.get_pixel(im.width() * x / 200, top + height * y / 200).0);
    for y in 58..138 {
        for x in 43..157 {
            if let Some(c) = sample(x, y) {
                // Fingertips and thin seams should not expand a pouch rectangle.
                let neighbours =
                    (y - 1..=y + 1).flat_map(|v| (x - 1..=x + 1).map(move |u| sample(u, v)));
                if neighbours.filter(|value| *value == Some(c)).count() < 5 {
                    continue;
                }
                let region = if !(82..121).contains(&y) || (90..110).contains(&x) {
                    2
                } else if x >= 110 {
                    0
                } else {
                    1
                };
                let spot = &mut counts[c][region];
                let [a, b, c, d] = spot.bounds.unwrap_or([x, y, x, y]);
                spot.bounds = Some([a.min(x), b.min(y), c.max(x), d.max(y)]);
                spot.area += 1;
                spot.dx += x.abs_diff(100);
                spot.y += y;
            }
        }
    }
    let mut hits = counts
        .into_iter()
        .zip(["blue", "orange", "red"])
        .filter_map(|([l, r, other], color)| {
            // Matching spots reinforce one another. A single weak spot
            // still needs 120 samples to count as a belt accessory.
            // A rotated pouch can expose less coloured fabric in back view.
            // Require a known pair of this colour and at least one full spot.
            let threshold = if expected_pair == Some(color) {
                85
            } else {
                100
            };
            let paired = l.area >= threshold && r.area >= threshold
                // Outer red slivers often belong to fingertips below cuffs.
                && l.dx <= 36*l.area && r.dx <= 36*r.area
                && Spot::consistent(Some(l), Some(r), false);
            let min_area = if paired { 100 } else { 120 };
            let threshold = if paired { threshold } else { 100 };
            if other.area * 3 > l.area + r.area || !(min_area..=900).contains(&l.area.max(r.area)) {
                return None;
            }
            Some(Belt {
                color,
                left: l.observed(threshold),
                right: r.observed(threshold),
            })
        });
    let item = hits.next()?;
    match hits.next() {
        None => Some(item),
        Some(other) if item.flanked_by_hands(other) && hits.next().is_none() => Some(item),
        _ => None,
    }
}

#[test]
fn narrow_rear_pouch_requires_an_existing_pair_and_one_full_spot() {
    let image = |left: u32, right: u32| {
        RgbImage::from_fn(200, 201, |x, y| {
            if (86..96).contains(&y)
                && ((70..70 + left).contains(&x) || (120..120 + right).contains(&x))
            {
                image::Rgb([210, 110, 24])
            } else {
                image::Rgb([248; 3])
            }
        })
    };
    let expected = detect(&image(14, 14), 0, 200).unwrap();
    let rear = image(9, 11);
    assert!(expected.detect_output(&rear, 0, 200, false).is_none());
    assert!(expected.matches(expected.detect_output(&rear, 0, 200, true), true));
    for invalid in [image(9, 9), image(0, 11), image(8, 11)] {
        assert!(expected.detect_output(&invalid, 0, 200, true).is_none());
    }
}

#[test]
fn large_fingertip_shadows_do_not_hide_a_pair_of_pouches() {
    let sample = |start| {
        RgbImage::from_fn(200, 201, |x, y| {
            let dx = x.abs_diff(100);
            if (14..34).contains(&dx) && (86..106).contains(&y) {
                image::Rgb([20, 80, 200])
            } else if (39..50).contains(&dx) && (start..start + 15).contains(&y) {
                image::Rgb([158, 89, 75])
            } else {
                image::Rgb([248; 3])
            }
        })
    };
    let expected = detect(&sample(160), 0, 200).unwrap();
    assert_eq!(detect(&sample(99), 0, 200), Some(expected));
    // Two different accessory colours at belt height remain ambiguous.
    assert!(detect(&sample(86), 0, 200).is_none());
}

#[test]
fn clasp_loss_is_visible_even_if_pouch_geometry_matches() {
    let sample = |missing: bool| {
        RgbImage::from_fn(200, 201, |x, y| {
            let x = if x >= 100 { x } else { 200 - x };
            if (120..124).contains(&x) && (92..96).contains(&y) && !missing {
                image::Rgb([207, 166, 69])
            } else if (113..133).contains(&x) && (85..108).contains(&y) {
                image::Rgb([24, 63, 176])
            } else {
                image::Rgb([240; 3])
            }
        })
    };
    let original = sample(false);
    let belt = detect(&original, 0, 200).unwrap();
    assert!(belt.gold_pair(&original, 0, 200));
    let mut lost = sample(true);
    for y in 92..96 {
        for x in 120..124 {
            lost.put_pixel(x, y, *original.get_pixel(x, y));
        }
    }
    let actual = detect(&lost, 0, 200).unwrap();
    assert!(belt.matches(Some(actual), false));
    assert!(!actual.gold_pair(&lost, 0, 200));
    for (w, h) in [(832, 1216), (624, 912)] {
        for (source, expected) in [(&original, true), (&lost, false)] {
            let scaled =
                image::imageops::resize(source, w, h, image::imageops::FilterType::Lanczos3);
            let observed = belt.detect_output(&scaled, 0, h - 1, false).unwrap();
            assert!(belt.matches(Some(observed), false));
            assert_eq!(observed.gold_pair(&scaled, 0, h - 1), expected);
        }
    }
}

#[test]
fn small_spots_require_a_matching_pair_at_the_same_height() {
    let image = |second: u32| {
        RgbImage::from_fn(200, 201, |x, y| {
            if (70..80).contains(&x) && (86..97).contains(&y)
                || (120..130).contains(&x) && (second..second + 11).contains(&y)
            {
                image::Rgb([210, 110, 24])
            } else {
                image::Rgb([248; 3])
            }
        })
    };
    assert!(detect(&image(170), 0, 200).is_none());
    assert!(detect(&image(105), 0, 200).is_none());
    let pair = detect(&image(86), 0, 200).unwrap();
    assert_eq!(pair.color, "orange");
    assert!(pair.left.is_some() && pair.right.is_some());
    let mut fingers = image(86);
    for y in 100..111 {
        for x in 140..150 {
            for u in [x, 200 - x] {
                fingers.put_pixel(u, y, image::Rgb([158, 89, 75]));
            }
        }
    }
    assert_eq!(detect(&fingers, 0, 200), Some(pair));
}

#[test]
fn dark_red_duplicate_and_remote_highlights() {
    let mut im = RgbImage::from_pixel(200, 200, image::Rgb([244; 3]));
    let red = image::Rgb([102, 25, 38]);
    for y in 83..101 {
        for x in 67..85 {
            im.put_pixel(x, y, red);
        }
    }
    for y in 113..116 {
        for x in 70..74 {
            im.put_pixel(x, y, red);
        }
    }
    let one = detect(&im, 0, 199).unwrap();
    let [_, _, _, bottom] = one.compact_region().unwrap();
    assert!(bottom < 110);
    for y in 87..110 {
        for x in 124..132 {
            im.put_pixel(x, y, red);
        }
    }
    assert!(!one.matches(detect(&im, 0, 199), false));
}

#[test]
fn belt_side_is_anatomical_and_clothing_is_excluded() {
    let mut im = RgbImage::from_pixel(200, 200, image::Rgb([244; 3]));
    let red = image::Rgb([180, 28, 30]);
    for y in 87..110 {
        for x in 115..130 {
            im.put_pixel(x, y, red);
        }
    }
    let a = detect(&im, 0, 199).unwrap();
    assert!(a.prompt().contains("left hip"));
    assert!(a.rear_prompt([false; 2]).0.contains("LEFT edge"));
    let bounds = a.compact_region().unwrap();
    assert!(bounds[0] > 100 && bounds[2] < 150);
    for y in 85..116 {
        im.put_pixel(144, y, red);
    }
    assert_eq!(detect(&im, 0, 199).unwrap().compact_region(), Some(bounds));
    let mut shifted = RgbImage::from_pixel(200, 200, image::Rgb([244; 3]));
    for y in 97..120 {
        for x in 115..130 {
            shifted.put_pixel(x, y, red);
        }
    }
    let displaced = detect(&shifted, 0, 199);
    assert!(displaced.is_some() && !a.matches(displaced, false));
    let mirrored = detect(&image::imageops::flip_horizontal(&im), 0, 199);
    assert!(
        mirrored
            .unwrap()
            .rear_prompt([false; 2])
            .1
            .contains("right hip")
    );
    assert!(a.matches(mirrored, true));
    assert!(!a.matches(mirrored, false));
    for y in 87..110 {
        for x in 70..85 {
            im.put_pixel(x, y, red);
        }
    }
    assert!(detect(&im, 0, 199).unwrap().prompt().contains("each hip"));
    assert!(detect(&im, 0, 199).unwrap().compact_region().is_none());
    for y in 70..110 {
        for x in 75..125 {
            im.put_pixel(x, y, red);
        }
    }
    assert_eq!(detect(&im, 0, 199), None);
}

#[test]
fn secondary_case_requires_an_opposite_pouch_and_a_vertical_run() {
    let mut im = RgbImage::from_pixel(200, 200, image::Rgb([241; 3]));
    for y in 88..108 {
        for x in 115..133 {
            im.put_pixel(x, y, image::Rgb([30, 53, 170]));
        }
    }
    for y in 120..125 {
        for x in 70..75 {
            im.put_pixel(x, y, image::Rgb([105, 66, 42]));
        }
    }
    assert_eq!(thigh_cases(&im, 0, 199), [false, false]);
    for y in 125..137 {
        for x in 70..75 {
            im.put_pixel(x, y, image::Rgb([105, 66, 42]));
        }
    }
    let cases = thigh_cases(&im, 0, 199);
    assert_eq!(cases, [true, false]);
    let belt = detect(&im, 0, 199).unwrap();
    let (prompt, lock) = belt.rear_prompt(cases);
    assert!(prompt.contains("blue pouch") && lock.contains("right thigh"));
    assert!(belt.opposite_case([false, true]).is_none());
    let mirror = image::imageops::flip_horizontal(&im);
    let reverse = detect(&mirror, 0, 199).unwrap();
    assert_eq!(
        reverse.opposite_case(thigh_cases(&mirror, 0, 199)),
        Some("left")
    );
    for y in 120..137 {
        for x in 125..130 {
            im.put_pixel(x, y, image::Rgb([105, 66, 42]));
        }
    }
    assert_eq!(thigh_cases(&im, 0, 199), [true, true]);
    assert!(belt.opposite_case([true, true]).is_none());
}
