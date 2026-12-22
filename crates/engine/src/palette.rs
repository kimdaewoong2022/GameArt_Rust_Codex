//! Local palette transfer, versioned as palette_oklab_v1 in the workflow hash.
//! Match smooth marginal distributions rather than replacing colours by swatches.
use anyhow::{Result, ensure};
use gameart_studio::{Job, Studio};
use image::{GenericImageView, ImageFormat, Pixel, RgbaImage};
use std::io::Cursor;

type Lab = [f32; 3];
const BINS: usize = 256;
type Curve = [f32; BINS];
type Histogram = [Curve; 3];
const SPAN: Lab = [1., 0.8, 0.8];

fn linear(c: u8) -> f32 {
    let x = c as f32 / 255.;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(c: f32) -> u8 {
    let x = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1. / 2.4) - 0.055
    };
    (255. * x).round().clamp(0., 255.) as u8
}

// Oklab with a D65 white point, using linear-light sRGB at both boundaries.
fn lab([r, g, b]: [u8; 3]) -> Lab {
    let [r, g, b] = [r, g, b].map(linear);
    let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
    [
        0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
        1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
        0.025904037 * l + 0.78277177 * m - 0.80867577 * s,
    ]
}

fn rgb([l, a, b]: Lab) -> [u8; 3] {
    let x = (l + 0.39633778 * a + 0.21580376 * b).powi(3);
    let y = (l - 0.105561346 * a - 0.06385417 * b).powi(3);
    let z = (l - 0.08948418 * a - 1.2914855 * b).powi(3);
    [
        4.0767417 * x - 3.3077116 * y + 0.23096994 * z,
        -1.268438 * x + 2.6097574 * y - 0.34131938 * z,
        -0.0041960863 * x - 0.7034186 * y + 1.7076147 * z,
    ]
    .map(srgb)
}

fn position(c: usize, x: f32) -> f32 {
    let value = if c == 0 { x } else { x / SPAN[c] + 0.5 };
    value.clamp(0., 1.) * (BINS - 1) as f32
}

// A white sheet around a character can occupy most of a frame. Taper its
// influence, and leave pure paper, transparent pixels and black ink unchanged.
fn weight(l: f32) -> f32 {
    (l / 0.16).clamp(0., 1.) * ((0.96 - l) / 0.09).clamp(0., 1.)
}

fn distribution<I: GenericImageView>(image: &I) -> Option<Histogram>
where
    I::Pixel: Pixel<Subpixel = u8>,
{
    let (w, h) = image.dimensions();
    // Repeated flat fills can put tens of thousands of fractional samples
    // into just two bins. Accumulate in f64 before normalizing each image.
    let mut hist = [[0f64; BINS]; 3];
    let mut total = 0f64;
    let step = ((w as f32 * h as f32 / 65536.).sqrt().ceil() as usize).max(1);
    for y in ((step / 2) as u32..h).step_by(step) {
        for x in ((step / 2) as u32..w).step_by(step) {
            let [r, g, b, alpha] = image.get_pixel(x, y).to_rgba().0;
            let color = lab([r, g, b]);
            let amount = weight(color[0]) * alpha as f32 / 255.;
            total += f64::from(amount);
            for c in 0..3 {
                let pos = position(c, color[c]);
                let lo = pos as usize;
                hist[c][lo] += f64::from(amount) * (1. - f64::from(pos.fract()));
                hist[c][(lo + 1).min(BINS - 1)] += f64::from(amount) * f64::from(pos.fract());
            }
        }
    }
    // Each image gets one vote independent of its area and aspect ratio.
    (total > 0.).then(|| hist.map(|channel| channel.map(|v| (v / total) as f32)))
}

fn cdf(hist: &Curve) -> Curve {
    let mut sum = 0.;
    hist.map(|mass| {
        // A small uniform prior gives empty bins a well-defined inverse.
        let v = mass * 0.995 + 0.005 / BINS as f32;
        let middle = sum + v * 0.5;
        sum += v;
        middle
    })
}

fn correction(source: &Curve, target: &Curve, channel: usize) -> Curve {
    let from = cdf(source);
    let to = cdf(target);
    let limit = if channel == 0 { 0.09 } else { 0.045 };
    let mut offsets = [0.; BINS];
    for (i, q) in from.iter().enumerate() {
        let j = to.partition_point(|p| p < q).min(BINS - 1);
        let lo = j.saturating_sub(1);
        let fraction = if to[j] > to[lo] {
            ((q - to[lo]) / (to[j] - to[lo])).clamp(0., 1.)
        } else {
            0.
        };
        let delta = (lo as f32 + fraction - i as f32) * SPAN[channel] / (BINS - 1) as f32;
        offsets[i] = delta.clamp(-limit, limit);
    }
    // Smooth the transfer curve, never the painting. The interpolation below
    // avoids visible steps on paper grain and continuous sky gradients.
    std::array::from_fn(|i| {
        let low = i.saturating_sub(3);
        let high = (i + 4).min(BINS);
        offsets[low..high].iter().sum::<f32>() / (high - low) as f32
    })
}

fn transfer(pixels: &mut RgbaImage, targets: &[Histogram], strength: u8) {
    if strength == 0 || targets.is_empty() {
        return;
    }
    let Some(source) = distribution(pixels) else {
        return;
    };
    let curves: Histogram = std::array::from_fn(|c| {
        let target = std::array::from_fn(|i| {
            targets.iter().map(|ref_hist| ref_hist[c][i]).sum::<f32>() / targets.len() as f32
        });
        correction(&source[c], &target, c)
    });
    for pixel in pixels.pixels_mut() {
        let [r, g, b, alpha] = pixel.0;
        if alpha == 0 {
            continue;
        }
        let mut color = lab([r, g, b]);
        let amount = strength as f32 / 100. * weight(color[0]);
        if amount == 0. {
            continue;
        }
        for c in 0..3 {
            let pos = position(c, color[c]);
            let i = pos as usize;
            let curve = &curves[c];
            let delta = curve[i] + (curve[(i + 1).min(BINS - 1)] - curve[i]) * pos.fract();
            color[c] += amount * delta;
        }
        pixel.0[..3].copy_from_slice(&rgb(color));
    }
}

/// Process only the generated layer. Run before any protected source pixels
/// are composited back. The input PNG and the project references stay intact.
pub fn apply_project_palette(studio: &Studio, pid: &str, job: &Job, png: &[u8]) -> Result<Vec<u8>> {
    if job.palette_strength == 0 {
        return Ok(png.to_vec());
    }
    ensure!(
        job.project_style
            && job.palette_strength <= 100
            && job.style_reference_id.is_some()
            && job.style_reference_id != job.secondary_style_reference_id,
        "팔레트 강도와 기준 화풍 이미지를 확인하세요."
    );
    let original = crate::media::decode_size(png, crate::graph::server_size(job))?;
    let alpha = original.color().has_alpha();
    let mut targets = Vec::with_capacity(2);
    for rid in job.style_reference_ids() {
        let (record, data) = crate::reference::checked(studio, pid, rid)?;
        let image = crate::reference::normalize(&data)?;
        ensure!(
            image.dimensions() == (record.width, record.height),
            "화풍 이미지 크기가 일치하지 않습니다."
        );
        if let Some(hist) = distribution(&image) {
            targets.push(hist)
        }
    }
    if targets.is_empty() {
        return Ok(png.to_vec());
    }
    let mut pixels = original.into_rgba8();
    transfer(&mut pixels, &targets, job.palette_strength);
    let output = image::DynamicImage::ImageRgba8(pixels);
    let mut bytes = Cursor::new(Vec::new());
    if alpha {
        output.write_to(&mut bytes, ImageFormat::Png)?;
    } else {
        output.into_rgb8().write_to(&mut bytes, ImageFormat::Png)?;
    }
    Ok(bytes.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn sample() -> RgbaImage {
        RgbaImage::from_fn(64, 32, |x, y| {
            let v = (x * 3 + 25) as u8;
            Rgba([v, v + (y / 2) as u8, v + 4, 255])
        })
    }

    fn solid(rgb: [u8; 3], n: u32) -> Histogram {
        distribution(&image::RgbImage::from_pixel(n, n, image::Rgb(rgb))).unwrap()
    }

    #[test]
    fn curve_is_neutral_for_an_identical_distribution_and_disabled_transfer() {
        let source = sample();
        let hist = distribution(&source).unwrap();
        let mut pixels = source.clone();
        transfer(&mut pixels, &[hist], 100);
        assert_eq!(pixels, source);
        transfer(&mut pixels, &[solid([220, 120, 100], 16)], 0);
        assert_eq!(pixels, source);
        for colour in [
            [0, 0, 0],
            [255, 255, 255],
            [245, 55, 10],
            [25, 120, 230],
            [40, 179, 39],
        ] {
            assert_eq!(rgb(lab(colour)), colour);
        }
    }

    #[test]
    fn strength_changes_midtones_while_preserving_alpha_paper_and_black() {
        let mut input = sample();
        input.put_pixel(0, 0, Rgba([252, 253, 250, 255]));
        input.put_pixel(1, 0, Rgba([0, 0, 0, 255]));
        input.put_pixel(2, 0, Rgba([165, 93, 40, 0]));
        input.put_pixel(3, 0, Rgba([88, 90, 92, 86]));
        let warm = solid([214, 120, 93], 16);
        let mut half = input.clone();
        let mut full = input.clone();
        transfer(&mut half, &[warm], 50);
        transfer(&mut full, &[warm], 100);
        for x in 0..3 {
            assert_eq!(full.get_pixel(x, 0), input.get_pixel(x, 0));
        }
        assert_eq!(full.get_pixel(3, 0)[3], 86);
        let red = |img: &RgbaImage| img.get_pixel(33, 16)[0];
        assert!(red(&input) < red(&half) && red(&half) < red(&full));
        assert!(distribution(&RgbaImage::new(6, 6)).is_none());
        assert!(distribution(&RgbaImage::from_pixel(4, 4, Rgba([255; 4]))).is_none());
    }

    #[test]
    fn two_reference_distributions_get_equal_weight_despite_size_and_order() {
        let run = |references: &[Histogram]| {
            let mut image = sample();
            transfer(&mut image, references, 60);
            image
        };
        let warm = [208, 140, 112];
        let cool = [68, 110, 136];
        let a = run(&[solid(warm, 16), solid(cool, 128)]);
        let b = run(&[solid(cool, 16), solid(warm, 128)]);
        assert!(
            a.pixels().zip(b.pixels()).all(|(x, y)| x
                .0
                .iter()
                .zip(y.0)
                .all(|(x, y)| x.abs_diff(y) <= 1))
        );
        assert_ne!(a, run(&[solid(warm, 16)]));
        assert_ne!(a, run(&[solid(cool, 16)]));
    }
}
