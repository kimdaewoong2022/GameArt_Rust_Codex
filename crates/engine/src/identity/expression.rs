//! Generate a close-up but only transfer the central features. The garment,
//! equipment, pose and every other exterior pixel come from the selected PNG.
use super::{PortraitCrop, RgbImage, imageops, projected, scaled};
use anyhow::{Result, ensure};
use gameart_studio::FaceMask;

/// Thousandths of the artist's square from crown to chin. The mouth and
/// eyebrows should fit inside the solid 80% of this ellipse. Leave space
/// above the resting brows so a surprised expression does not crop them.
pub const EXPRESSION_MASK: FaceMask = FaceMask {
    cx: 500,
    cy: 600,
    rx: 250,
    ry: 300,
};

fn radius_squared(region: PortraitCrop, x: u32, y: u32) -> f64 {
    let m = EXPRESSION_MASK;
    let axis = |pixel: u32, center: u32, radius: u32| {
        ((f64::from(pixel) + 0.5) * 1000. / f64::from(region.size) - f64::from(center))
            / f64::from(radius)
    };
    axis(x, m.cx, m.rx).powi(2) + axis(y, m.cy, m.ry).powi(2)
}

pub(crate) fn expression(
    source: &RgbImage,
    generated: &RgbImage,
    face: PortraitCrop,
    width: u32,
    height: u32,
) -> Result<RgbImage> {
    // Recheck on recovery before allocating the final canvas. The decoded
    // server PNG bounds only the square tile in this mode.
    ensure!(
        (512..=1536).contains(&width)
            && (512..=1536).contains(&height)
            && width * height <= 1_572_864
            && generated.width() == generated.height(),
        "표정용 얼굴 이미지와 전신 출력 크기를 확인하세요."
    );
    let mut output = imageops::resize(source, width, height, imageops::FilterType::Lanczos3);
    let region = projected(source, &output, face)?;
    let patch = imageops::resize(
        generated,
        region.size,
        region.size,
        imageops::FilterType::Lanczos3,
    );
    for (x, y, overlay) in patch.enumerate_pixels() {
        let r2 = radius_squared(region, x, y);
        if r2 >= 1. {
            continue;
        }
        let t = ((1. - r2.sqrt()) * 5.).min(1.);
        let alpha = t * t * (3. - 2. * t);
        let base = output.get_pixel_mut(region.x + x, region.y + y);
        for (a, b) in base.0.iter_mut().zip(overlay.0) {
            *a = (f64::from(*a) * (1. - alpha) + f64::from(b) * alpha).round() as u8;
        }
    }
    Ok(output)
}

#[derive(Debug, Default)]
pub struct ExpressionStats {
    /// Number of protected pixels checked.
    pub exterior: usize,
    /// Any difference outside the mask is an error, even in a single channel.
    pub altered: usize,
    /// Pixels inside with at least one channel differing by more than 40.
    pub changed: usize,
    pub issue: Option<String>,
}

/// Verify the decoded final PNG after saving, including recovery. This checks
/// for visible change, not the semantic expression (e.g. smile versus frown).
pub fn expression_stats(
    source: &RgbImage,
    output: &RgbImage,
    face: PortraitCrop,
) -> Result<ExpressionStats> {
    let region = projected(source, output, face)?;
    let reference = scaled(source, output);
    let mut stats = ExpressionStats::default();
    for ((x, y, p), q) in output.enumerate_pixels().zip(reference.pixels()) {
        let dx = x.wrapping_sub(region.x);
        let dy = y.wrapping_sub(region.y);
        if dx >= region.size || dy >= region.size || radius_squared(region, dx, dy) >= 1. {
            stats.exterior += 1;
            stats.altered += usize::from(p != q);
        } else if (0..3).any(|i| p[i].abs_diff(q[i]) > 40) {
            stats.changed += 1;
        }
    }
    if stats.altered > 0 {
        stats.issue = Some("표정 편집 영역 밖의 의상 또는 전신이 변경되었습니다.".into());
    } else if stats.changed * 1000 <= 2 * (region.size as usize).pow(2) {
        stats.issue = Some("얼굴 표정의 변화가 적습니다. 눈과 입을 확인하세요.".into());
    }
    Ok(stats)
}
