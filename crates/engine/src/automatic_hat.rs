//! Locate the exposed face below a tall hat without moving the portrait crop.
use gameart_studio::{FaceMask, PortraitCrop};
use image::RgbImage;

fn sampler(
    im: &RgbImage,
    top: u32,
    height: u32,
    crop: PortraitCrop,
) -> impl Fn(i32, u32) -> [u8; 3] + Copy + '_ {
    let center = crop.x + crop.size / 2;
    move |dx, dy| {
        let x = (center as i64 + dx as i64 * height as i64 / 1000).clamp(0, im.width() as i64 - 1);
        im.get_pixel(x as u32, top + dy * height / 1000).0
    }
}

// Some crowns are above the scalp on a narrow stem, without a brim.
// Require a broad ornament, a sustained gap, and exposed skin below it.
pub(super) fn crest(im: &RgbImage, top: u32, height: u32, crop: PortraitCrop) -> Option<FaceMask> {
    let bg = im.get_pixel(0, 0);
    let pixel = sampler(im, top, height, crop);
    let span = |dy| {
        (-85..=85)
            .filter(|&dx| {
                let p = pixel(dx, dy);
                (0..3).any(|i| p[i].abs_diff(bg[i]) > 55)
            })
            .count()
    };
    let ornament = (10..95).find(|&dy| span(dy) >= 46)?;
    let gap = (ornament + 10..155).find(|&dy| (dy..dy + 8).all(|y| span(y) <= 17))?;
    let skin = |dy| {
        (-35..=35).filter(move |&dx| {
            let [r, g, b] = pixel(dx, dy);
            r > 65
                && g > 32
                && r.saturating_sub(g) > 14
                && g.saturating_sub(b) > 6
                && (r as u16) < 3 * g as u16
        })
    };
    let start = (gap + 8..gap + 48).find(|&y| skin(y).count() >= 30)?;
    if start < 95
        || (start..start + 72)
            .filter(|&y| skin(y).count() >= 30)
            .count()
            < 45
    {
        return None;
    }
    let mut offsets: Vec<_> = (start..start + 72).flat_map(skin).collect();
    let mid = offsets.len() / 2;
    let dx = *offsets.select_nth_unstable(mid).1;
    let mask = FaceMask {
        cx: (500 + dx * height as i32 / crop.size as i32) as u32,
        cy: ((top - crop.y) * 1000 + (start + 57) * height) / crop.size,
        rx: height * 46 / crop.size,
        ry: height * 56 / crop.size,
    };
    mask.valid().then_some(mask)
}

pub(super) fn mask(im: &RgbImage, top: u32, height: u32, crop: PortraitCrop) -> Option<FaceMask> {
    let bg = im.get_pixel(0, 0);
    let sample = sampler(im, top, height, crop);
    let foreground = |p: [u8; 3]| (0..3).any(|i| p[i].abs_diff(bg[i]) > 55);
    let span = |dy| (-115..=115).filter(|&x| foreground(sample(x, dy))).count();
    // A narrow crown or plume widens abruptly into a brim.
    if (12..50).step_by(4).filter(|&y| span(y) < 85).count() < 7 {
        return None;
    }
    let brim = (88..200).step_by(2).find(|&y| span(y) >= 140)?;
    let warm = |[r, g, b]: [u8; 3]| {
        r > 66
            && g > 32
            && r.saturating_sub(g) >= 14
            && g.saturating_sub(b) > 6
            && (r as u16) < 3 * g as u16
    };
    let skin = |dy| (-32..=32).filter(move |&dx| warm(sample(dx, dy)));
    // A broad shoulder line can mimic a brim underneath an exposed face.
    if (55..brim).filter(|&dy| skin(dy).count() >= 32).count() >= 14 {
        return None;
    }
    let start = (brim..brim + 48).find(|&dy| skin(dy).count() >= 26)?;
    if start < 135
        || (start + 6..start + 43)
            .filter(|&y| skin(y).count() >= 30)
            .count()
            < 19
    {
        return None;
    }
    let mut offsets: Vec<_> = (start + 8..start + 43).flat_map(skin).collect();
    let mid = offsets.len() / 2;
    let dx = *offsets.select_nth_unstable(mid).1;
    let cy = ((top - crop.y) * 1000 + (start + 38) * height) / crop.size;
    let m = FaceMask {
        cx: (500 + dx * height as i32 / crop.size as i32) as u32,
        cy,
        rx: 143,
        ry: 131,
    };
    m.valid().then_some(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn crest_keeps_the_ornament_outside_the_eye_and_mouth_edit() {
        let crop = PortraitCrop {
            x: 115,
            y: 10,
            size: 370,
        };
        for (stem, skin, expected) in [(4, true, true), (28, true, false), (4, false, false)] {
            let im = RgbImage::from_fn(600, 1100, |x, y| {
                let dx = x.abs_diff(300);
                if (40..130).contains(&y) && dx < 43 || (130..155).contains(&y) && dx < stem {
                    Rgb([190, 35, 46])
                } else if skin && (155..265).contains(&y) && dx < 38 {
                    Rgb([105, 66, 49])
                } else {
                    Rgb([247; 3])
                }
            });
            let result = crest(&im, 40, 1000, crop);
            assert_eq!(result.is_some(), expected);
            if let Some(m) = result {
                assert!(m.cy - m.ry > (130 - crop.y) * 1000 / crop.size);
                for y in [197, 238] {
                    assert!(m.cy.abs_diff((y - crop.y) * 1000 / crop.size) < m.ry);
                }
            }
        }
    }

    #[test]
    fn tall_hat_requires_a_brim_and_exposed_face() {
        let crop = PortraitCrop {
            x: 115,
            y: 10,
            size: 370,
        };
        for (brim, face, expected) in [
            (true, Some([209, 146, 104]), true),
            (true, Some([97, 61, 44]), true),
            (false, Some([209, 146, 104]), false),
            (true, None, false),
        ] {
            let im = RgbImage::from_fn(600, 1100, |x, y| {
                if (278..323).contains(&x) && (40..201).contains(&y)
                    || brim && (215..385).contains(&x) && (190..202).contains(&y)
                {
                    Rgb([46, 28, 74])
                } else if let Some(color) = face
                    && (282..338).contains(&x)
                    && (202..266).contains(&y)
                {
                    Rgb(color)
                } else {
                    Rgb([248; 3])
                }
            });
            let found = mask(&im, 40, 1000, crop);
            assert_eq!(found.is_some(), expected);
            if let Some(m) = found {
                assert!(m.valid());
                assert!(m.cx > 500);
                let mouth = (254 - crop.y) * 1000 / crop.size;
                assert!(m.cy.abs_diff(mouth) < m.ry);
                assert!(m.cy - m.ry > 460);
            }
        }
    }
}
