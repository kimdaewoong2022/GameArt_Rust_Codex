use crate::{
    comfy::MAX_PNG,
    weights::{WEIGHTS, hash},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gameart_studio::{Job, Studio};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use serde_json::json;
use std::{
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::PathBuf,
};
use tempfile::{Builder, NamedTempFile};

mod composite;

pub(super) fn decode(bytes: &[u8], job: &Job) -> Result<DynamicImage> {
    decode_size(bytes, (job.width, job.height))
}

pub(super) fn decode_size(bytes: &[u8], size: (u32, u32)) -> Result<DynamicImage> {
    ensure!(
        bytes.len() as u64 <= MAX_PNG && bytes.get(0..8) == Some(b"\x89PNG\r\n\x1a\n"),
        "PNG 파일 형식 오류"
    );
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(size.0.min(1536));
    limits.max_image_height = Some(size.1.min(1536));
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().context("PNG 디코딩 실패")?;
    ensure!(
        (image.width(), image.height()) == size,
        "출력 크기가 요청과 일치하지 않습니다."
    );
    Ok(image)
}

fn read_png(path: PathBuf) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_PNG + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_PNG, "이미지 크기 초과");
    Ok(bytes)
}

pub(crate) fn save(studio: &Studio, pid: &str, job: &Job, bytes: &[u8]) -> Result<String> {
    // Correct the generated layer first. Protected source pixels (face, outfit
    // exterior and equipment) must survive the final composite unchanged.
    let corrected = (job.palette_strength > 0)
        .then(|| crate::apply_project_palette(studio, pid, job, bytes))
        .transpose()?;
    let bytes = corrected.as_deref().unwrap_or(bytes);
    let generated = decode_size(bytes, crate::graph::server_size(job))?;
    let composite = composite::png(studio, pid, job, generated)?;
    let bytes = composite.as_deref().unwrap_or(bytes);
    let digest = hash(bytes);
    let target = studio.image_path(pid, &job.id)?;
    if target.try_exists()? {
        ensure!(
            hash(&read_png(target)?) == digest,
            "기존 원본과 서버 결과가 다릅니다. 원본을 보존했습니다."
        );
        return Ok(digest);
    }
    let mut file = NamedTempFile::new_in(studio.staging_dir(pid)?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    ensure!(
        hash(&read_png(file.path().to_owned())?) == digest,
        "저장 중 파일이 변경되었습니다."
    );
    file.persist_noclobber(target).map_err(|e| e.error)?;
    Ok(digest)
}

pub(super) fn checked(studio: &Studio, pid: &str, job: &Job) -> Result<Vec<u8>> {
    ensure!(
        job.state == "succeeded" && job.mode == "real",
        "실제 생성이 완료된 작업만 열 수 있습니다."
    );
    let output = job.output.as_ref().context("생성 이력 누락")?;
    let bytes = read_png(studio.image_path(pid, &job.id)?)?;
    ensure!(
        hash(&bytes) == output.sha256,
        "HASH_MISMATCH · 원본 파일이 변경되었습니다."
    );
    Ok(bytes)
}

pub fn image_data(studio: &Studio, pid: &str, jid: &str) -> Result<String> {
    let job = studio.job(pid, jid)?;
    let bytes = checked(studio, pid, &job)?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}

pub(super) fn safe_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    let device = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|p| {
            upper
                .strip_prefix(p)
                .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        });
    !device
        && (1..=80).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub struct Proof<'a> {
    pub actor: &'a str,
    pub evidence: &'a str,
    pub rights_confirmed: bool,
}

/// Internal proofing only. Commercial delivery has a separate rights gate.
pub fn export_png(
    studio: &Studio,
    pid: &str,
    jid: &str,
    name: &str,
    proof: Proof<'_>,
) -> Result<PathBuf> {
    ensure!(
        safe_name(name),
        "영문, 숫자, 밑줄, 하이픈만 사용하고 예약어를 피하세요."
    );
    ensure!(
        proof.rights_confirmed
            && !proof.actor.trim().is_empty()
            && !proof.evidence.trim().is_empty()
            && proof.actor.chars().count() <= 100
            && proof.evidence.chars().count() <= 4000,
        "RIGHTS_BLOCKED · 확인자와 모델 및 창작물 검토 근거가 필요합니다."
    );
    let reviews = studio.reviews(pid, jid)?;
    ensure!(
        reviews
            .first()
            .is_some_and(|r| r.input.status == "approved"),
        "최종 검수에서 채택된 원본만 출력할 수 있습니다."
    );
    let job = studio.job(pid, jid)?;
    ensure!(
        job.trashed_at.is_none(),
        "휴지통에 있는 이미지는 복원 후 출력하세요."
    );
    let bytes = checked(studio, pid, &job)?;
    let image = decode(&bytes, &job)?;
    let mut clean = Cursor::new(Vec::new());
    image.write_to(&mut clean, ImageFormat::Png)?;
    let clean = clean.into_inner();
    let exports = studio.project_dir(pid)?.join("exports");
    let target = exports.join(name);
    let unique = || -> Result<()> {
        for entry in fs::read_dir(&exports)? {
            ensure!(
                !entry?
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(name),
                "이름이 중복됩니다. 다른 이름을 선택하세요."
            );
        }
        Ok(())
    };
    unique()?;
    let draft = Builder::new()
        .prefix("proof-")
        .tempdir_in(studio.staging_dir(pid)?)?;
    let public = draft.path().join("preview");
    let private = draft.path().join("private");
    fs::create_dir(&public)?;
    fs::create_dir(&private)?;
    let filename = format!("{name}.png");
    fs::write(public.join(&filename), &clean)?;
    let reference = job
        .reference_id
        .as_deref()
        .map(|rid| crate::reference::checked(studio, pid, rid).map(|(source, _)| source))
        .transpose()?;
    let style_reference = job
        .style_reference_id
        .as_deref()
        .map(|rid| crate::reference::checked(studio, pid, rid).map(|(source, _)| source))
        .transpose()?;
    let secondary = job
        .secondary_style_reference_id
        .as_deref()
        .map(|rid| crate::reference::checked(studio, pid, rid).map(|(source, _)| source))
        .transpose()?;
    let log = json!({"purpose":"internal_preview","job":job,"reference":reference,"styleReference":style_reference,"secondaryStyleReference":secondary,"reviewHistory":reviews,
        "actor":proof.actor,"evidence":proof.evidence,"checkedWeights":WEIGHTS.iter().map(|w|
            json!({"name":w.name,"sha256":w.sha})).collect::<Vec<_>>(),
        "file":filename,"outputSha256":hash(&clean)});
    fs::write(
        private.join("record.json"),
        serde_json::to_vec_pretty(&log)?,
    )?;
    studio.with_publication_lock(pid, || -> Result<()> {
        ensure!(
            studio.job(pid, jid)?.trashed_at.is_none(),
            "휴지통에 있는 이미지는 복원 후 출력하세요."
        );
        ensure!(
            serde_json::to_value(studio.reviews(pid, jid)?)? == log["reviewHistory"],
            "검수 내용이 변경되었습니다. 다시 확인하세요."
        );
        ensure!(
            studio.project_dir(pid)?.join("exports") == exports,
            "출력 경로가 변경되었습니다."
        );
        unique()?;
        fs::rename(draft.path(), &target)?;
        Ok(())
    })??;
    Ok(target.join("preview"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expression_accepts_only_face_tile_but_saves_and_recovers_full_body() {
        use image::{Rgb, RgbImage};
        use uuid::Uuid;
        let folder = tempfile::tempdir().unwrap();
        let studio = Studio::open(folder.path()).unwrap();
        let pid = studio
            .create_project(
                serde_json::from_value(json!({
                    "name":"표정", "genre":"RPG", "aspect":"2:3",
                    "style":{"palette":"","line":"","detail":"","lighting":"","exclusions":""}
                }))
                .unwrap(),
            )
            .unwrap()
            .id;
        let png = |w, h, color| {
            let mut bytes = Cursor::new(Vec::new());
            RgbImage::from_pixel(w, h, Rgb([color; 3]))
                .write_to(&mut bytes, ImageFormat::Png)
                .unwrap();
            bytes.into_inner()
        };
        let body = png(512, 768, 215);
        let source =
            crate::import_reference(&studio, &pid, "coat.png", &STANDARD.encode(&body), true)
                .unwrap();
        studio.enqueue_batch(&pid, serde_json::from_value(json!({
            "batchId":Uuid::new_v4().to_string(),"mode":"real","version":1,
            "kind":"character","referenceId":source.id,"width":512,"height":768,
            "identity":{"anchorId":source.id,"mode":"expression","face":{"x":156,"y":20,"size":200}},
            "seeds":["44"],"views":[gameart_studio::CHARACTER_VIEWS[3]],
            "prompt":"Smile.","excluded":[],"lowMemory":true
        })).unwrap()).unwrap();
        let job = studio.claim_next(&pid, true).unwrap().unwrap();
        let tile = png(512, 512, 20);
        assert!(decode(&tile, &job).is_err());
        assert!(save(&studio, &pid, &job, &body).is_err());
        let digest = save(&studio, &pid, &job, &tile).unwrap();
        assert_eq!(save(&studio, &pid, &job, &tile).unwrap(), digest);
        let saved = read_png(studio.image_path(&pid, &job.id).unwrap()).unwrap();
        let result = decode(&saved, &job).unwrap().into_rgb8();
        assert_eq!(result.dimensions(), (512, 768));
        assert_eq!(result.get_pixel(256, 150), &Rgb([20; 3]));
        assert_eq!(result.get_pixel(256, 250), &Rgb([215; 3]));
    }

    #[test]
    fn only_safe_basenames() {
        for bad in [
            "", "../x", "CON", "prn", "COM2", "Lpt1", "a\\b", "x:y", "x.png", "x ", ".",
        ] {
            assert!(!safe_name(bad));
        }
        assert!(safe_name("keeper_front-v1"));
    }
}
