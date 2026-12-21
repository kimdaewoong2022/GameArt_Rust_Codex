use crate::weights::hash;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_studio::{
    MAX_REFERENCE_AXIS, MAX_REFERENCE_PNG, Reference, Studio, validate_reference_size,
};
use image::{DynamicImage, ImageDecoder, ImageFormat, Limits, Rgb, RgbImage};
use std::{
    fs::File,
    io::{Cursor, Read},
};

const MAX_INPUT: usize = 16 * 1024 * 1024;

fn decode_still(mut decoder: impl ImageDecoder, limits: Limits) -> Result<DynamicImage> {
    let (width, height) = decoder.dimensions();
    validate_reference_size(width, height)?;
    decoder.set_limits(limits)?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

pub(super) fn normalize(bytes: &[u8]) -> Result<RgbImage> {
    use image::codecs::{jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder};
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_REFERENCE_AXIS);
    limits.max_image_height = Some(MAX_REFERENCE_AXIS);
    limits.max_alloc = Some(160 * 1024 * 1024);
    let input = Cursor::new(bytes);
    let image = match image::guess_format(bytes).ok() {
        Some(ImageFormat::Png) => {
            let decoder = PngDecoder::with_limits(input, limits.clone())?;
            ensure!(!decoder.is_apng()?, "움직이는 PNG는 사용할 수 없습니다.");
            decode_still(decoder, limits)?
        }
        Some(ImageFormat::Jpeg) => decode_still(JpegDecoder::new(input)?, limits)?,
        Some(ImageFormat::WebP) => {
            let decoder = WebPDecoder::new(input)?;
            ensure!(
                !decoder.has_animation(),
                "움직이는 WebP는 사용할 수 없습니다."
            );
            decode_still(decoder, limits)?
        }
        _ => anyhow::bail!("PNG, JPEG, WebP 이미지 한 장을 선택하세요."),
    };
    if !image.color().has_alpha() {
        return Ok(image.into_rgb8());
    }
    // LoadImage's RGB output ignores alpha. Flatten before upload so hidden
    // pixels never influence the edit and the saved preview matches its input.
    let rgba = image.into_rgba8();
    Ok(RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        Rgb([r, g, b].map(|c| 255 - ((u16::from(255 - c) * u16::from(a) + 127) / 255) as u8))
    }))
}

pub fn import_reference(
    studio: &Studio,
    pid: &str,
    name: &str,
    base64: &str,
    rights_confirmed: bool,
) -> Result<Reference> {
    ensure!(
        rights_confirmed,
        "RIGHTS_BLOCKED · 참조 이미지 사용 권한을 확인하세요."
    );
    ensure!(
        !base64.is_empty() && base64.len() <= MAX_INPUT.div_ceil(3) * 4,
        "16 MiB 이하의 참조 이미지를 선택하세요."
    );
    let bytes = STANDARD.decode(base64).context("참조 이미지 전송 오류")?;
    ensure!(
        bytes.len() <= MAX_INPUT,
        "참조 이미지가 16 MiB를 초과합니다."
    );
    let image = normalize(&bytes).context("참조 이미지를 읽을 수 없습니다.")?;
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png)?;
    let bytes = png.into_inner();
    Ok(studio.register_reference(
        pid,
        name,
        image.width(),
        image.height(),
        &hash(&bytes),
        rights_confirmed,
        &bytes,
    )?)
}

/// Verify the exact bytes used for preview, upload or proofing, even after a restart.
pub(crate) fn checked(studio: &Studio, pid: &str, rid: &str) -> Result<(Reference, Vec<u8>)> {
    let reference = studio.reference(pid, rid)?;
    let mut bytes = Vec::new();
    File::open(studio.reference_path(pid, rid)?)?
        .take(MAX_REFERENCE_PNG + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_REFERENCE_PNG && hash(&bytes) == reference.sha256,
        "HASH_MISMATCH · 참조 이미지가 변경되었습니다. 원본을 확인하세요."
    );
    Ok((reference, bytes))
}

pub fn reference_image(studio: &Studio, pid: &str, rid: &str) -> Result<String> {
    let (_, bytes) = checked(studio, pid, rid)?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}
