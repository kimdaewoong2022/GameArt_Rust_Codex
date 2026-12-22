//! A strand or neckline can move a few pixels while the head stays in place.
//! Align supporting edges only within the existing lower feather. The center
//! stays pixel-exact and the garment beyond the selected box is never warped.
use super::{PortraitCrop, RgbImage, depth};
use image::Rgb;

const BANDS: usize = 6;

fn gradient(image: &RgbImage, x: u32, y: u32) -> f32 {
    let light = |p: &Rgb<u8>| (f32::from(p[0]) + 2. * f32::from(p[1]) + f32::from(p[2])) * 0.25;
    light(image.get_pixel(x + 1, y)) - light(image.get_pixel(x - 1, y))
}

fn offsets(source: &RgbImage, output: &RgbImage, face: PortraitCrop) -> [f32; BANDS] {
    let bottom = face.y + face.size - 1;
    if bottom + 1 == output.height() {
        return [0.; BANDS];
    }
    let band = (face.size * 7).div_ceil(100);
    let limit = (face.size / 32).min(12);
    let rows = bottom - band..bottom - band / 4;
    std::array::from_fn(|i| {
        let edge = |n: usize| face.x + face.size * n as u32 / BANDS as u32;
        let columns =
            edge(i).max(face.x + limit + 1)..edge(i + 1).min(face.x + face.size - limit - 1);
        // Match the direction and strength of contours. Absolute colors can
        // differ markedly, particularly when the new fabric is much darker.
        let correlation = |shift: i32| {
            let (mut energy, mut product, mut support) = (0., 0., 0);
            for y in rows.clone() {
                let mut strong = false;
                for x in columns.clone() {
                    let a = gradient(source, x, y);
                    let b = gradient(output, x.wrapping_add_signed(shift), y);
                    energy += a * a + b * b;
                    product += a * b;
                    strong |= a * b > 40. * 40.;
                }
                support += usize::from(strong);
            }
            if support * 2 < rows.len() || energy == 0. {
                0.
            } else {
                2. * product / energy
            }
        };
        let mut best = (correlation(0) + 0.12).max(0.55);
        let mut delta = 0;
        for shift in -(limit as i32)..=limit as i32 {
            let value = correlation(shift);
            if value > best {
                best = value;
                delta = shift;
            }
        }
        delta as f32
    })
}

fn mix(a: Rgb<u8>, b: Rgb<u8>, t: f32) -> Rgb<u8> {
    Rgb(std::array::from_fn(|i| {
        (f32::from(a[i]) * (1. - t) + f32::from(b[i]) * t).round() as u8
    }))
}

pub(super) fn join(source: &RgbImage, output: &mut RgbImage, face: PortraitCrop) {
    let (w, h) = output.dimensions();
    let offsets = offsets(source, output, face);
    let mut row = Vec::with_capacity(face.size as usize);
    for y in 0..face.size {
        for x in 0..face.size {
            let t = depth(x, y, face, w, h);
            let original = *source.get_pixel(face.x + x, face.y + y);
            if t >= 1. {
                row.push(original);
                continue;
            }
            let alpha = t * t * (3. - 2. * t);
            let delta = if (face.size - 1 - y) * 100 < face.size * 7 {
                let band = ((x as f32 + 0.5) * BANDS as f32 / face.size as f32 - 0.5)
                    .clamp(0., (BANDS - 1) as f32);
                let a = offsets[band.floor() as usize];
                a + (offsets[band.ceil() as usize] - a) * band.fract()
            } else {
                0.
            };
            let pixel = |image: &RgbImage, shift: f32| {
                let at = (x as f32 + shift).clamp(0., (face.size - 1) as f32);
                let sample = |i| *image.get_pixel(face.x + i, face.y + y);
                mix(
                    sample(at.floor() as u32),
                    sample(at.ceil() as u32),
                    at.fract(),
                )
            };
            // Interpolate corresponding points from both sides of the seam.
            row.push(mix(
                pixel(output, alpha * delta),
                pixel(source, (alpha - 1.) * delta),
                alpha,
            ));
        }
        // Never let a shifted read sample an already blended neighbor.
        for (x, pixel) in row.drain(..).enumerate() {
            output.put_pixel(face.x + x as u32, face.y + y, pixel);
        }
    }
}
