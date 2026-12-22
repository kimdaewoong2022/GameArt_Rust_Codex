//! Local screening for an illustrated head selected by the artist. A visual
//! similarity score cannot establish identity. Occlusion, profile views and
//! dramatic lighting need human review.
use anyhow::{Result, ensure};
use gameart_studio::PortraitCrop;
use image::{RgbImage, imageops};
use std::borrow::Cow;

mod expression;
mod matching;
mod seam;
pub(crate) use expression::expression;
pub use expression::{EXPRESSION_MASK, ExpressionStats, expression_stats};
#[cfg(test)]
mod tests;

#[derive(Debug)]
pub struct Comparison {
    pub issue: Option<String>,
    /// 0..=100. Includes hair and face contrast as well as color.
    pub score: u32,
    /// Best matching output region. On weak scores it may miss the head.
    pub located: PortraitCrop,
}

/// Map the original head box to the output, including resolution reductions.
/// A square is used for matching even when the canvas is slightly rounded.
fn projected(reference: &RgbImage, output: &RgbImage, face: PortraitCrop) -> Result<PortraitCrop> {
    let (w, h) = output.dimensions();
    // Also bound the summed area table when called outside the queue.
    gameart_studio::validate_reference_size(reference.width(), reference.height())?;
    gameart_studio::validate_reference_size(w, h)?;
    ensure!(
        face.fits(reference.width(), reference.height()) && w.min(h) >= 64,
        "기준본의 얼굴 영역과 출력 크기를 확인하세요."
    );
    let sx = f64::from(w) / f64::from(reference.width());
    let sy = f64::from(h) / f64::from(reference.height());
    let size = (f64::from(face.size) * sx.min(sy)).round() as u32;
    let offset = |pos: u32, scale: f64, limit: u32| {
        let center = (f64::from(pos) + f64::from(face.size) * 0.5) * scale;
        ((center - f64::from(size) * 0.5).round() as u32).min(limit - size)
    };
    Ok(PortraitCrop {
        x: offset(face.x, sx, w),
        y: offset(face.y, sy, h),
        size,
    })
}

pub fn compare(reference: &RgbImage, output: &RgbImage, face: PortraitCrop) -> Result<Comparison> {
    let expected = projected(reference, output, face)?;
    ensure!(
        expected.size >= 64,
        "출력에서 얼굴이 64px보다 작아 확대 검수가 필요합니다."
    );
    Ok(matching::find(reference, output, face, expected))
}

fn outfit_region(
    reference: &RgbImage,
    output: &RgbImage,
    face: PortraitCrop,
) -> Result<Option<PortraitCrop>> {
    let region = projected(reference, output, face)?;
    let fits = gameart_studio::rear_aspect_fits(
        reference.width(),
        reference.height(),
        output.width(),
        output.height(),
    );
    Ok((fits && region.size >= 64).then_some(region))
}

fn scaled<'a>(reference: &'a RgbImage, output: &RgbImage) -> Cow<'a, RgbImage> {
    if reference.dimensions() == output.dimensions() {
        Cow::Borrowed(reference)
    } else {
        Cow::Owned(imageops::resize(
            reference,
            output.width(),
            output.height(),
            imageops::FilterType::Lanczos3,
        ))
    }
}

// Fade only inside the selected square. Leave room at the bottom for a new
// neckline. Never fade against an image boundary that has no seam.
fn depth(x: u32, y: u32, region: PortraitCrop, w: u32, h: u32) -> f32 {
    let size = region.size;
    let edge = |pos: u32, flat: bool, fraction: f32| {
        if flat {
            1.
        } else {
            pos as f32 / (size as f32 * fraction)
        }
    };
    edge(x, region.x == 0, 0.06)
        .min(edge(size - 1 - x, region.x + size == w, 0.06))
        .min(edge(y, region.y == 0, 0.04))
        .min(edge(size - 1 - y, region.y + size == h, 0.07))
        .min(1.)
}

/// Clothing only. Do not paste a second head onto a shifted or re-framed
/// person. In that case leave the candidate untouched for manual review.
pub fn preserve_head(
    reference: &RgbImage,
    output: &mut RgbImage,
    face: PortraitCrop,
) -> Result<()> {
    let Some(region) = outfit_region(reference, output, face)? else {
        return Ok(());
    };
    let found = matching::find(reference, output, face, region);
    // Use doubled centers to avoid half-pixel rounding. Reject movement
    // exceeding 7% of the crop width or a scale change exceeding 12%.
    let delta = |p: u32, q: u32| (p * 2 + region.size).abs_diff(q * 2 + found.located.size);
    if found.score < 55
        || delta(region.x, found.located.x) * 100 > region.size * 14
        || delta(region.y, found.located.y) * 100 > region.size * 14
        || found.located.size.abs_diff(region.size) * 100 > region.size * 12
    {
        return Ok(());
    }
    seam::join(&scaled(reference, output), output, region);
    Ok(())
}

/// Verify the immutable core against the decoded saved result, including
/// when saving was interrupted and later recovered.
pub fn head_preserved(reference: &RgbImage, output: &RgbImage, face: PortraitCrop) -> bool {
    let Ok(Some(region)) = outfit_region(reference, output, face) else {
        return false;
    };
    let (w, h) = output.dimensions();
    let source = scaled(reference, output);
    (0..region.size).all(|y| {
        (0..region.size).all(|x| {
            depth(x, y, region, w, h) < 1.
                || source.get_pixel(region.x + x, region.y + y)
                    == output.get_pixel(region.x + x, region.y + y)
        })
    })
}
