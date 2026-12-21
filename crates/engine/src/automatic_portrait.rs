use image::{Rgb, RgbImage};

// An expression can erase part of a cheek even when the protected pixels
// outside the mask are intact. Trace only background connected to an edge,
// so the whites of the eyes and teeth are not counted as missing face.
pub(super) fn missing_outline(before: &RgbImage, after: &RgbImage, bg: Rgb<u8>) -> bool {
    let (w, h) = after.dimensions();
    let mut run = 0;
    for y in 0..h {
        let mut exposed = 0;
        for right in [false, true] {
            for i in 0..w / 2 {
                let x = if right { w - 1 - i } else { i };
                let p = after.get_pixel(x, y);
                if (0..3).any(|k| p[k].abs_diff(bg[k]) > 55) {
                    break;
                }
                let q = before.get_pixel(x, y);
                if (0..3).any(|k| q[k].abs_diff(bg[k]) > 80) {
                    exposed += 1;
                }
            }
        }
        if exposed * 100 >= w {
            run += 1;
            if run * 40 >= h {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

#[test]
fn outline_loss_requires_sustained_exposure_connected_to_the_edge() {
    let bg = Rgb([245; 3]);
    let before = RgbImage::from_fn(400, 400, |x, _| {
        if (100..300).contains(&x) {
            Rgb([95; 3])
        } else {
            bg
        }
    });
    for (x0, w, h, missing) in [
        (100, 4, 10, true),
        (296, 4, 10, true),
        (165, 70, 24, false),
        (100, 3, 40, false),
        (100, 15, 9, false),
    ] {
        let mut after = before.clone();
        for y in 145..145 + h {
            for x in x0..x0 + w {
                after.put_pixel(x, y, bg);
            }
        }
        assert_eq!(missing_outline(&before, &after, bg), missing);
    }
    let mut bilateral = before.clone();
    for y in 150..161 {
        for x in [100, 101, 298, 299] {
            bilateral.put_pixel(x, y, bg);
        }
    }
    assert!(missing_outline(&before, &bilateral, bg));
}

// Keep the same editable reference pixels when zooming past the edge of
// a wide staff head. Avoid cutting off hair if the gear overlaps the head.
pub(super) fn frame_portrait(
    crop: gameart_studio::PortraitCrop,
    mask: gameart_studio::FaceMask,
    gear: &[gameart_studio::RearPatch],
    width: u32,
) -> (gameart_studio::PortraitCrop, gameart_studio::FaceMask) {
    let center = crop.x + crop.size / 2;
    let mut start = crop.x;
    let mut end = crop.x + crop.size;
    for p in gear {
        let left = p.x * width / 1000;
        let right = ((p.x + p.w) * width).div_ceil(1000);
        // Rear patches include a margin around the shaft and finial.
        if right < center && right > crop.x + width / 60 {
            start = start.max(right - width / 120);
        } else if left > center && left + width / 60 < crop.x + crop.size {
            end = end.min(left + width / 120);
        }
    }
    // Trim only the affected side to leave more room for necklaces.
    let size = end - start;
    if size == crop.size || size < 128 || size * 100 < crop.size * 83 {
        return (crop, mask);
    }
    let inset = start - crop.x;
    let down = (crop.size - size) / 12;
    let mapped = gameart_studio::FaceMask {
        cx: (mask.cx * crop.size).saturating_sub(inset * 1000) / size,
        cy: (mask.cy * crop.size).saturating_sub(down * 1000) / size,
        rx: (mask.rx * crop.size).div_ceil(size),
        ry: (mask.ry * crop.size).div_ceil(size),
    };
    if mapped.valid() {
        (
            gameart_studio::PortraitCrop {
                x: start,
                y: crop.y + down,
                size,
            },
            mapped,
        )
    } else {
        (crop, mask)
    }
}

#[test]
fn staff_framing_keeps_the_mask_on_the_same_reference_pixels() {
    use gameart_studio::{FaceMask, PortraitCrop, RearPatch};
    let crop = PortraitCrop {
        x: 300,
        y: 50,
        size: 400,
    };
    let mask = FaceMask {
        cx: 475,
        cy: 415,
        rx: 175,
        ry: 180,
    };
    let patch = RearPatch {
        x: 150,
        y: 10,
        w: 200,
        h: 320,
    };
    for x in [150, 650] {
        let (c, m) = frame_portrait(crop, mask, &[RearPatch { x, ..patch }], 1000);
        assert!(c.fits(1000, 1400) && c.size < crop.size && m.valid());
        assert!(if x < 500 {
            c.x > 330
        } else {
            c.x + c.size < 670
        });
        let original = [
            crop.x * 1000 + crop.size * mask.cx,
            crop.y * 1000 + crop.size * mask.cy,
            crop.size * mask.rx,
            crop.size * mask.ry,
        ];
        let projected = [
            c.x * 1000 + c.size * m.cx,
            c.y * 1000 + c.size * m.cy,
            c.size * m.rx,
            c.size * m.ry,
        ];
        for (a, b) in original.into_iter().zip(projected) {
            assert!(a.abs_diff(b) < 1000);
        }
    }
    for x in [20, 235] {
        assert_eq!(
            frame_portrait(crop, mask, &[RearPatch { x, ..patch }], 1000),
            (crop, mask)
        );
    }
    let low = FaceMask { cy: 800, ..mask };
    assert_eq!(frame_portrait(crop, low, &[patch], 1000), (crop, low));
}
