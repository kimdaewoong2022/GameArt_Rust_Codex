//! Conservative estimates for distinctively coloured hip accessories on plain paper.
use image::RgbImage;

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
    fn observed(self) -> Option<Self> {
        (self.area >= 100).then_some(self)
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
    // Avoid covering a hand or a jacket with a sparse or scattered patch.
    pub fn patch(self, top: u32, height: u32, canvas: u32) -> Option<gameart_studio::RearPatch> {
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
        let patch = gameart_studio::RearPatch {
            x: (x - 2) * 5,
            y: (top + height * (y - 2) / 200) * 1000 / canvas,
            w: (w + 4) * 5,
            h: height * (h + 4) * 5 / canvas,
        };
        patch.valid().then_some(patch)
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

    // Only used when a single compact attachment is protected by a patch.
    pub fn rear_prompt(self) -> (String, String) {
        let (edge, hip) = if self.left.is_some() {
            ("LEFT", "left")
        } else {
            ("RIGHT", "right")
        };
        (
            format!(
                "Same full figure from behind. Exactly one {} pouch beside the hand at the {edge} edge of the waist. The other side is plain fabric.",
                self.color
            ),
            format!("single {} pouch at {hip} hip", self.color),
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
            if other.area * 3 > l.area + r.area || !(120..=900).contains(&l.area.max(r.area)) {
                return None;
            }
            Some(Belt {
                color,
                left: l.observed(),
                right: r.observed(),
            })
        });
    let item = hits.next()?;
    hits.next().is_none().then_some(item)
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
    let patch = one.patch(0, 199, 200).unwrap();
    assert!(patch.y + patch.h < 560);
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
    assert!(a.rear_prompt().0.contains("LEFT edge"));
    let patch = a.patch(0, 199, 200).unwrap();
    assert!(patch.x > 500 && patch.valid());
    for y in 85..116 {
        im.put_pixel(144, y, red);
    }
    assert_eq!(detect(&im, 0, 199).unwrap().patch(0, 199, 200), Some(patch));
    let mut shifted = RgbImage::from_pixel(200, 200, image::Rgb([244; 3]));
    for y in 97..120 {
        for x in 115..130 {
            shifted.put_pixel(x, y, red);
        }
    }
    let displaced = detect(&shifted, 0, 199);
    assert!(displaced.is_some() && !a.matches(displaced, false));
    let mirrored = detect(&image::imageops::flip_horizontal(&im), 0, 199);
    assert!(mirrored.unwrap().rear_prompt().1.contains("right hip"));
    assert!(a.matches(mirrored, true));
    assert!(!a.matches(mirrored, false));
    for y in 87..110 {
        for x in 70..85 {
            im.put_pixel(x, y, red);
        }
    }
    assert!(detect(&im, 0, 199).unwrap().prompt().contains("each hip"));
    assert!(detect(&im, 0, 199).unwrap().patch(0, 199, 200).is_none());
    for y in 70..110 {
        for x in 75..125 {
            im.put_pixel(x, y, red);
        }
    }
    assert_eq!(detect(&im, 0, 199), None);
}
