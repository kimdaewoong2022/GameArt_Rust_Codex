//! Local, deterministic compositing on a verified copy of the reference.
use anyhow::{Context, Result, ensure};
use gameart_studio::{FaceMask, Job, PortraitCrop, RearPatch, Studio};
use image::{DynamicImage, GrayImage, ImageFormat, Rgb, RgbImage, imageops};
use std::io::Cursor;

pub(super) fn png(
    studio: &Studio,
    pid: &str,
    job: &Job,
    generated: DynamicImage,
) -> Result<Option<Vec<u8>>> {
    if !crate::graph::has_protected_regions(job) {
        return Ok(None);
    }
    let rid = job.reference_id.as_deref().context("합성 기준본 누락")?;
    // Re-read and verify even after a reconnect or interrupted save.
    let (source, bytes) = crate::reference::checked(studio, pid, rid)?;
    crate::graph::validate_transform(job, source.width, source.height)?;
    let original = crate::reference::normalize(&bytes)?;
    ensure!(
        original.dimensions() == (source.width, source.height),
        "기준본 해상도가 기록과 다릅니다."
    );
    let mut generated = generated.into_rgb8();
    let output = if let Some(edit) = &job.identity {
        if edit.mode == "expression" {
            crate::identity::expression(&original, &generated, edit.face, job.width, job.height)?
        } else {
            // Align before limiting the edit so a protected exterior is always
            // copied verbatim, including after a reduced-resolution retry.
            crate::identity::preserve_head(&original, &mut generated, edit.face)?;
            limit_outfit(&original, &mut generated, &edit.regions);
            generated
        }
    } else if let Some(mask) = job.face_mask {
        let crop = job.portrait_crop.context("얼굴 참조 영역 누락")?;
        portrait(&original, &generated, crop, mask)
    } else {
        rear(original, generated, &job.rear_patches)
    };
    let mut png = Cursor::new(Vec::new());
    output.write_to(&mut png, ImageFormat::Png)?;
    Ok(Some(png.into_inner()))
}

fn smoothstep(base: &mut Rgb<u8>, overlay: Rgb<u8>, t: f64) {
    let alpha = t * t * (3.0 - 2.0 * t);
    for (dst, src) in base.0.iter_mut().zip(overlay.0) {
        *dst = (f64::from(*dst) * (1.0 - alpha) + f64::from(src) * alpha).round() as u8;
    }
}

// The feather lies wholly inside the ellipse. Outside pixels match the resized crop.
fn portrait(
    original: &RgbImage,
    generated: &RgbImage,
    crop: PortraitCrop,
    mask: FaceMask,
) -> RgbImage {
    let (width, height) = generated.dimensions();
    let region = imageops::crop_imm(original, crop.x, crop.y, crop.size, crop.size);
    let mut output = imageops::resize(&*region, width, height, imageops::FilterType::Lanczos3);
    let axis = |pos: u32, side: u32, center: u32, radius: u32| {
        ((f64::from(pos) + 0.5) * 1000.0 / f64::from(side) - f64::from(center)) / f64::from(radius)
    };
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let dx = axis(x, width, mask.cx, mask.rx);
        let dy = axis(y, height, mask.cy, mask.ry);
        let r2 = dx * dx + dy * dy;
        if r2 < 1.0 {
            let t = ((1.0 - r2.sqrt()) * 5.0).min(1.0);
            smoothstep(pixel, *generated.get_pixel(x, y), t);
        }
    }
    output
}

fn distance(a: Rgb<u8>, b: Rgb<u8>) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()
}

// Only assume a light paper background when all four borders agree.
fn paper(image: &RgbImage) -> Option<Rgb<u8>> {
    let (w, h) = image.dimensions();
    let color = *image.get_pixel(0, 0);
    let close = |x, y| distance(color, *image.get_pixel(x, y)) <= 16;
    (color.0.iter().all(|&v| v >= 195)
        && (0..w).all(|x| close(x, 0) && close(x, h - 1))
        && (0..h).all(|y| close(0, y) && close(w - 1, y)))
    .then_some(color)
}

// A narrow isolated shaft can move a few pixels at the top or bottom
// edge of the patch. Align the continuation only on plain backgrounds.
fn join_shaft(
    source: &RgbImage,
    target: &mut RgbImage,
    paper: Rgb<u8>,
    horizontal: std::ops::Range<u32>,
    edge: u32,
    direction: i32,
) {
    let span = |image: &RgbImage, y: u32, range: std::ops::Range<u32>| {
        let mut dark = range
            .clone()
            .filter(|&x| distance(*image.get_pixel(x, y), paper) > 60);
        let start = dark.next()?;
        let end = dark.next_back()?;
        let width = end - start + 1;
        (start >= range.start + 16
            && end + 16 < range.end
            && (6..=48).contains(&width)
            && width * 3 < horizontal.end - horizontal.start
            && (dark.count() as u32 + 2) * 10 >= width * 9)
            .then_some((start, end))
    };
    let Some((a, b)) = span(source, edge, horizontal.clone()) else {
        return;
    };
    let Some((c, d)) = span(target, edge, horizontal.clone()) else {
        return;
    };
    let offset = (c + d) as f64 / 2.0 - (a + b) as f64 / 2.0;
    if !(1.5..=12.0).contains(&offset.abs()) || (d - c).abs_diff(b - a) > 4 {
        return;
    }
    // Measure the available uninterrupted length before tapering the shift.
    // End at zero even when the shaft runs into a hand or sleeve.
    let track = c.saturating_sub(32).max(horizontal.start)..(d + 32).min(horizontal.end);
    let mut rows = Vec::new();
    for step in -4..96 {
        let y = (edge as i32 + step * direction) as u32;
        if y >= source.height() {
            break;
        }
        let Some((first, last)) = span(target, y, track.clone()) else {
            break;
        };
        if (last - first).abs_diff(d - c) > 5 || first.abs_diff(c) > 15 {
            break;
        }
        rows.push((step, y, first, last));
    }
    let length = rows.len() as f64 - 4.0;
    if length < 5.0 * offset.abs() {
        return;
    }
    let mut row = Vec::new();
    for (step, y, first, last) in rows {
        let shift = offset * (1.0 - (step.max(0) as f64 / length));
        row.clear();
        for x in first - 14..=last + 14 {
            let pos =
                (x as f64 + shift).clamp(horizontal.start as f64, (horizontal.end - 1) as f64);
            let mut pixel = *target.get_pixel(pos.floor() as u32, y);
            smoothstep(
                &mut pixel,
                *target.get_pixel(pos.ceil() as u32, y),
                pos.fract(),
            );
            row.push((x, pixel));
        }
        for (x, pixel) in row.drain(..) {
            target.put_pixel(x, y, pixel);
        }
    }
}

fn patch_depths(width: u32, height: u32, patches: &[RearPatch], feather: u8) -> GrayImage {
    // Take the maximum depth so overlaps cannot double the opacity.
    let mut depths = GrayImage::new(width, height);
    for p in patches {
        let left = p.x * width / 1000;
        let top = p.y * height / 1000;
        let right = ((p.x + p.w) * width).div_ceil(1000);
        let bottom = ((p.y + p.h) * height).div_ceil(1000);
        for y in top..bottom {
            let dy = (y - top).min(bottom - 1 - y);
            for x in left..right {
                let dx = (x - left).min(right - 1 - x);
                let depth = &mut depths.get_pixel_mut(x, y)[0];
                *depth = (*depth).max(dx.min(dy).min(u32::from(feather)) as u8);
            }
        }
    }
    depths
}

// New trousers can expose paper where the original coat was. Only recolor
// paper connected to the verified outer border, not an enclosed pale garment.
fn exposed_paper(image: &RgbImage, paper: Rgb<u8>) -> GrayImage {
    use std::collections::VecDeque;
    let (w, h) = image.dimensions();
    let mut mask = GrayImage::new(w, h);
    let mut queue = VecDeque::from([(0u32, 0u32)]);
    mask.put_pixel(0, 0, image::Luma([1]));
    while let Some((x, y)) = queue.pop_front() {
        for (i, j) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if i < w
                && j < h
                && mask.get_pixel(i, j)[0] == 0
                && distance(*image.get_pixel(i, j), paper) <= 16
            {
                mask.put_pixel(i, j, image::Luma([1]));
                queue.push_back((i, j));
            }
        }
    }
    mask
}

fn limit_outfit(original: &RgbImage, output: &mut RgbImage, regions: &[RearPatch]) {
    let matte = paper(original)
        .zip(paper(output))
        .filter(|(a, b)| distance(*a, *b) <= 24)
        .map(|(a, b)| (a, b, exposed_paper(output, b)));
    if regions.is_empty() && matte.is_none() {
        return;
    }
    let (width, height) = output.dimensions();
    let scaled;
    let resized = if original.dimensions() == output.dimensions() {
        original
    } else {
        scaled = imageops::resize(original, width, height, imageops::FilterType::Lanczos3);
        &scaled
    };
    let depths = (!regions.is_empty()).then(|| patch_depths(width, height, regions, 6));
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let src = *resized.get_pixel(x, y);
        if src == *pixel {
            continue;
        }
        let mut t = depths
            .as_ref()
            .map_or(0.0, |d| 1.0 - f64::from(d.get_pixel(x, y)[0]) / 6.0);
        if let Some((a, b, exposed)) = &matte {
            if exposed.get_pixel(x, y)[0] != 0 && distance(src, *a) > 12 {
                *pixel = *a;
            } else {
                t = t.max(paper_weight(src, *pixel, *a, *b));
            }
        }
        if t >= 1.0 {
            *pixel = src;
        } else if t > 0.0 {
            smoothstep(pixel, src, t);
        }
    }
}

fn paper_weight(src: Rgb<u8>, pixel: Rgb<u8>, a: Rgb<u8>, b: Rgb<u8>) -> f64 {
    let delta = distance(src, a).max(distance(pixel, b));
    ((24.0 - f64::from(delta)) / 12.0).clamp(0.0, 1.0)
}

fn rear(original: RgbImage, mut output: RgbImage, patches: &[RearPatch]) -> RgbImage {
    let (width, height) = output.dimensions();
    let original = if original.dimensions() == output.dimensions() {
        original
    } else {
        imageops::resize(&original, width, height, imageops::FilterType::Lanczos3)
    };
    imageops::flip_horizontal_in_place(&mut output);
    let matte = paper(&original)
        .zip(paper(&output))
        .filter(|(a, b)| distance(*a, *b) <= 24);
    // Floor the start and ceil the exclusive end in unmirrored reference space.
    let depths = patch_depths(width, height, patches, 4);
    for p in patches {
        let left = p.x * width / 1000;
        let top = p.y * height / 1000;
        let right = ((p.x + p.w) * width).div_ceil(1000);
        let bottom = ((p.y + p.h) * height).div_ceil(1000);
        if let Some((background, _)) = matte {
            join_shaft(&original, &mut output, background, left..right, top, -1);
            join_shaft(
                &original,
                &mut output,
                background,
                left..right,
                bottom - 1,
                1,
            );
        }
    }
    for (x, y, depth) in depths.enumerate_pixels() {
        let pixel = output.get_pixel_mut(x, y);
        let src = *original.get_pixel(x, y);
        let mut t = f64::from(depth[0]) / 4.0;
        // A paper tint change would otherwise reveal a rectangle. Only
        // transfer background where both images agree it is blank.
        if let Some((a, b)) = matte {
            t = t.max(paper_weight(src, *pixel, a, b));
        }
        if t > 0.0 {
            smoothstep(pixel, src, t);
        }
    }
    imageops::flip_horizontal_in_place(&mut output);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outfit_matches_shared_paper_without_erasing_the_new_silhouette() {
        let bg = Rgb([254, 254, 236]);
        let next = Rgb([247, 248, 237]);
        let mut source = RgbImage::from_pixel(200, 300, bg);
        source.put_pixel(60, 210, Rgb([28; 3]));
        source.put_pixel(65, 210, Rgb([28; 3]));
        let mut out = RgbImage::from_pixel(200, 300, next);
        for (x, y) in [(64, 210), (66, 210), (65, 209), (65, 211)] {
            out.put_pixel(x, y, Rgb([28; 3]));
        }
        out.put_pixel(85, 20, bg);
        out.put_pixel(120, 150, Rgb([68, 78, 76]));
        limit_outfit(&source, &mut out, &[]);
        assert_eq!(*out.get_pixel(60, 210), bg);
        assert_eq!(*out.get_pixel(65, 210), next);
        assert_eq!(*out.get_pixel(85, 20), bg);
        assert_eq!(*out.get_pixel(84, 20), bg);
        assert_eq!(*out.get_pixel(120, 150), Rgb([68, 78, 76]));
        let mut textured = RgbImage::from_pixel(200, 300, next);
        textured.put_pixel(0, 72, Rgb([22; 3]));
        let copy = textured.clone();
        limit_outfit(&source, &mut textured, &[]);
        assert_eq!(copy, textured);
    }

    #[test]
    fn outfit_boundary_is_inside_selection_and_overlaps_do_not_compound() {
        let original = RgbImage::from_fn(200, 300, |x, y| Rgb([x as u8, y as u8, 0]));
        let scaled = imageops::resize(&original, 100, 150, imageops::FilterType::Lanczos3);
        let p = RearPatch {
            x: 200,
            y: 200,
            w: 600,
            h: 600,
        };
        let mut a = RgbImage::from_pixel(100, 150, Rgb([255; 3]));
        let mut b = a.clone();
        limit_outfit(&original, &mut a, &[p]);
        limit_outfit(&original, &mut b, &[p, p]);
        assert_eq!(a, b);
        for (x, y, pixel) in a.enumerate_pixels() {
            if !(20..80).contains(&x) || !(30..120).contains(&y) {
                assert_eq!(pixel, scaled.get_pixel(x, y));
            }
        }
        assert_eq!(*a.get_pixel(26, 36), Rgb([255; 3]));
        assert!((1..255).contains(&a.get_pixel(23, 60)[2]));
    }

    #[test]
    fn isolated_shaft_meets_the_patch_and_returns_to_the_generated_grip() {
        let paper = Rgb([249, 247, 236]);
        let ink = Rgb([74, 35, 30]);
        let src = RgbImage::from_fn(256, 256, |x, y| {
            if (122..135).contains(&x) && (20..230).contains(&y) {
                ink
            } else {
                paper
            }
        });
        let mut generated = RgbImage::from_fn(256, 256, |x, y| {
            if (128..141).contains(&x) && (20..230).contains(&y) {
                ink
            } else {
                Rgb([241, 239, 226])
            }
        });
        imageops::flip_horizontal_in_place(&mut generated);
        let result = rear(
            src,
            generated,
            &[RearPatch {
                x: 250,
                y: 0,
                w: 500,
                h: 400,
            }],
        );
        let mut previous = 122;
        for y in 96..220 {
            assert_eq!(*result.get_pixel(189, y), paper);
            let first = (0..256_u32)
                .find(|&x| result.get_pixel(255 - x, y)[0] < 165)
                .unwrap();
            assert!(first.abs_diff(previous) <= 1);
            previous = first;
        }
        assert_eq!(previous, 128);
    }

    #[test]
    fn textured_background_and_unrelated_colors_do_not_enable_paper_matching() {
        let mut generated = RgbImage::from_pixel(128, 128, Rgb([231, 231, 231]));
        generated.put_pixel(8, 0, Rgb([150, 150, 150]));
        let source = RgbImage::from_pixel(128, 128, Rgb([240, 240, 240]));
        let out = rear(
            source,
            generated.clone(),
            &[RearPatch {
                x: 0,
                y: 0,
                w: 250,
                h: 250,
            }],
        );
        assert_eq!(out.get_pixel(70, 70), generated.get_pixel(70, 70));
        assert_eq!(*out.get_pixel(110, 10), Rgb([240, 240, 240]));
    }
}
