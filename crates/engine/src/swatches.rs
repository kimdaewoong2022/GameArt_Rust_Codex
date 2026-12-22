//! Shape-reduced style samples used for paired image conditioning. Only these
//! derived inputs go to the model. Palette statistics use the verified originals.
use anyhow::Result;
use image::{ImageFormat, Rgb, RgbImage, imageops};
use std::io::Cursor;

const COUNT: i32 = 12;
const STEP: i32 = 56;
const SIZE: u32 = (COUNT * STEP) as u32;

struct Patch {
    x: i32,
    y: i32,
    sx: i32,
    sy: i32,
    orientation: u32,
}

fn reflect(n: i32, limit: u32) -> u32 {
    let period = limit * 2;
    let pos = n.rem_euclid(period as i32) as u32;
    pos.min(period - 1 - pos)
}

impl Patch {
    fn sample(&self, src: &RgbImage, x: i32, y: i32) -> [u8; 3] {
        let mut dx = x - self.x;
        let mut dy = y - self.y;
        if self.orientation & 1 != 0 {
            std::mem::swap(&mut dx, &mut dy);
        }
        if self.orientation & 2 != 0 {
            dx = -dx;
        }
        if self.orientation & 4 != 0 {
            dy = -dy;
        }
        src.get_pixel(
            reflect(self.sx + dx, src.width()),
            reflect(self.sy + dy, src.height()),
        )
        .0
    }
}

// Fixed local sampling order keeps retries reproducible. Use jittered cells
// and fade only at their borders to avoid imprinting a rectangular grid.
fn mosaic(src: &RgbImage) -> RgbImage {
    let mut state = 0x34c2_9461_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let mut cells: Vec<_> = (0..COUNT * COUNT).collect();
    for i in (1..cells.len()).rev() {
        cells.swap(i, next() as usize % (i + 1));
    }
    let patches: Vec<_> = cells
        .into_iter()
        .enumerate()
        .map(|(i, cell)| {
            let i = i as i32;
            Patch {
                x: i % COUNT * STEP + 9 + (next() % 38) as i32,
                y: i / COUNT * STEP + 9 + (next() % 38) as i32,
                sx: ((cell % COUNT * 2 + 1) * src.width() as i32) / (2 * COUNT),
                sy: ((cell / COUNT * 2 + 1) * src.height() as i32) / (2 * COUNT),
                orientation: next(),
            }
        })
        .collect();
    RgbImage::from_fn(SIZE, SIZE, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let mut first = (i32::MAX, 0usize);
        let mut second = first;
        for row in (y / STEP - 1).max(0)..=(y / STEP + 1).min(COUNT - 1) {
            for col in (x / STEP - 1).max(0)..=(x / STEP + 1).min(COUNT - 1) {
                let i = (row * COUNT + col) as usize;
                let p = &patches[i];
                let d = (x - p.x).pow(2) + (y - p.y).pow(2);
                if d < first.0 {
                    second = first;
                    first = (d, i);
                } else if d < second.0 {
                    second = (d, i);
                }
            }
        }
        let a = patches[first.1].sample(src, x, y);
        let gap = second.0 - first.0;
        if gap >= STEP * 10 {
            return Rgb(a);
        }
        let b = patches[second.1].sample(src, x, y);
        let t = STEP * 10 - gap;
        Rgb(std::array::from_fn(|c| {
            let sum = (STEP * 20 - t) * i32::from(a[c]) + t * i32::from(b[c]);
            ((sum + STEP * 10) / (STEP * 20)) as u8
        }))
    })
}

/// Create a temporary PNG without moving or editing the stored artwork.
pub fn prepare(bytes: &[u8]) -> Result<Vec<u8>> {
    let image = crate::reference::normalize(bytes)?;
    // Keep small sources bounded too, so a single cutout cannot contain
    // their entire composition. Never stretch the reference's aspect ratio.
    let short = image.width().min(image.height());
    let scale = (short.clamp(640, 1024) as f64 / short as f64)
        .min(4096. / image.width().max(image.height()) as f64);
    let image = if scale == 1. {
        image
    } else {
        imageops::resize(
            &image,
            (image.width() as f64 * scale).round() as u32,
            (image.height() as f64 * scale).round() as u32,
            imageops::FilterType::Triangle,
        )
    };
    let mut output = Cursor::new(Vec::new());
    mosaic(&image).write_to(&mut output, ImageFormat::Png)?;
    Ok(output.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_spreads_local_marks_across_the_frame_without_modifying_source() {
        let input = RgbImage::from_fn(SIZE, SIZE, |x, _| {
            if x < SIZE / 2 {
                Rgb([70, 60, 50])
            } else {
                Rgb([220, 186, 167])
            }
        });
        let mut png = Cursor::new(Vec::new());
        input.write_to(&mut png, ImageFormat::Png).unwrap();
        let bytes = png.into_inner();
        let first = prepare(&bytes).unwrap();
        assert_eq!(first, prepare(&bytes).unwrap());
        assert_eq!(image::load_from_memory(&bytes).unwrap().into_rgb8(), input);
        let swatches = image::load_from_memory(&first).unwrap().into_rgb8();
        assert_eq!(swatches.dimensions(), (SIZE, SIZE));
        for x in [0, SIZE / 2] {
            let half = imageops::crop_imm(&swatches, x, 0, SIZE / 2, SIZE).to_image();
            assert!(half.pixels().any(|p| p[0] == 70));
            assert!(half.pixels().any(|p| p[0] == 220));
        }
        assert!(prepare(b"invalid").is_err());
    }

    #[test]
    fn reflects_a_single_pixel_and_leaves_solid_colour_constant() {
        let colour = Rgb([29, 92, 180]);
        let image = mosaic(&RgbImage::from_pixel(1, 1, colour));
        assert!(image.pixels().all(|p| *p == colour));
    }
}
