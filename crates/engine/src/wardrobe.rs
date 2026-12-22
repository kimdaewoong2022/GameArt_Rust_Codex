//! Conservative review hint for full-body poses derived from an approved outfit.
//! Compare broad colour changes, not exact pixels on moving sleeves and seams.
use gameart_studio::PortraitCrop;
use image::RgbImage;

fn band(image: &RgbImage, face: PortraitCrop, start: u32, end: u32) -> Option<[u8; 3]> {
    let (w, h) = image.dimensions();
    if !face.fits(w, h) || face.y + face.size > h / 2 {
        return None;
    }
    let center = face.x + face.size / 2;
    let span = (w / 10).min((face.size - 1) / 2);
    let top = face.y + face.size;
    let left = center - span;
    // Use medians to tolerate narrow strips of hair, straps and shadows.
    let mut colors = [[0u8; 17 * 17]; 3];
    for row in 0..17 {
        let y = top + (h - top) * (start * 16 + (end - start) * row) / 1600;
        for col in 0..17 {
            let x = left + span * col / 8;
            let pixel = image.get_pixel(x, y);
            for (channel, values) in colors.iter_mut().enumerate() {
                values[(row * 17 + col) as usize] = pixel[channel];
            }
        }
    }
    Some(colors.map(|mut values| *values.select_nth_unstable(17 * 17 / 2).1))
}

pub(crate) fn color_change(
    reference: &RgbImage,
    face: PortraitCrop,
    pose: &RgbImage,
    matched: PortraitCrop,
) -> bool {
    [(6, 22), (39, 60)].into_iter().any(|(top, bottom)| {
        let a = band(reference, face, top, bottom);
        let b = band(pose, matched, top, bottom);
        a.zip(b).is_some_and(|(a, b)| {
            let delta = std::array::from_fn::<_, 3, _>(|i| u16::from(a[i].abs_diff(b[i])));
            delta.iter().sum::<u16>() > 165 || delta.into_iter().max().unwrap() > 108
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    const HEAD: PortraitCrop = PortraitCrop {
        x: 64,
        y: 12,
        size: 64,
    };

    #[test]
    fn distinguishes_old_shirt_or_trousers_despite_matching_face() {
        let costume = |top, pants, scale: u32| {
            RgbImage::from_fn(192 * scale, 320 * scale, |x, y| {
                if (x / scale).abs_diff(96) > 28 || y / scale < 80 {
                    return Rgb([240; 3]);
                }
                if (x / scale).abs_diff(96) <= 2 {
                    return Rgb([20; 3]);
                }
                Rgb(if y / scale < 153 { top } else { pants })
            })
        };
        let blue = [25, 80, 172];
        let dark = [40, 50, 60];
        let original = costume(blue, dark, 1);
        let changed = |top, pants| {
            color_change(
                &original,
                HEAD,
                &costume(top, pants, 2),
                PortraitCrop {
                    x: 128,
                    y: 24,
                    size: 128,
                },
            )
        };
        assert!(!changed([30, 75, 166], dark));
        assert!(changed([220, 60, 41], dark));
        assert!(changed(blue, [228, 226, 193]));
    }

    #[test]
    fn skips_portrait_or_unreliable_location() {
        let src = RgbImage::new(192, 320);
        let out = RgbImage::from_pixel(192, 320, Rgb([222; 3]));
        assert!(!color_change(
            &src,
            HEAD,
            &out,
            PortraitCrop { y: 214, ..HEAD }
        ));
        assert!(!color_change(
            &src,
            HEAD,
            &out,
            PortraitCrop { x: 170, ..HEAD }
        ));
    }
}
