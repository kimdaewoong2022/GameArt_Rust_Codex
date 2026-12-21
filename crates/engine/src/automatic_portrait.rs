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
