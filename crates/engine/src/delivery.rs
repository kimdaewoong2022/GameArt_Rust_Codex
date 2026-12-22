//! Customer files are generated exclusively from decoded pixels and an explicit
//! allowlist. There is no directory walk when writing the public ZIP.
use crate::{
    media::{self, safe_name},
    weights::{WEIGHTS, hash},
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use gameart_studio::{Job, Studio};
use image::{
    DynamicImage, ImageFormat, ImageReader, Limits, Rgba, RgbaImage,
    imageops::{self, FilterType},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashSet},
    fs::{self, File},
    io::{Cursor, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Delivery {
    pub name: String,
    pub actor: String,
    pub items: Vec<Item>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MaskRights {
    pub origin: String,
    pub evidence: String,
    pub attribution: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    pub job_id: String,
    pub name: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub fit: String,
    pub crop_confirmed: bool,
    pub pivot: [f32; 2],
    #[serde(skip_serializing)]
    pub mask: Option<String>,
    pub mask_rights: Option<MaskRights>,
    pub edge_confirmed: bool,
    pub framing_confirmed: bool,
}

fn text_ok(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 4000
}

fn validate(item: &Item, job: &Job) -> Result<()> {
    ensure!(
        safe_name(&item.name),
        "예약어와 경로를 제외한 영문, 숫자, 밑줄, 하이픈만 사용하세요."
    );
    ensure!(
        matches!(item.format.as_str(), "png" | "webp"),
        "PNG 또는 무손실 WebP를 선택하세요."
    );
    ensure!(
        (1..=8192).contains(&item.width)
            && (1..=8192).contains(&item.height)
            && item.width * item.height <= 16_777_216,
        "출력 크기는 변당 최대 8192px, 전체 16,777,216픽셀입니다."
    );
    ensure!(
        item.pivot.iter().all(|n| (0.0..=1.0).contains(n)),
        "피벗은 좌측 상단 기준으로 0~1 사이여야 합니다."
    );
    ensure!(
        item.framing_confirmed,
        "출력 구도, 잘림, 여백 및 피벗을 확인하세요."
    );
    match item.fit.as_str() {
        "original" => ensure!(
            (item.width, item.height) == (job.width, job.height),
            "원본 유지 시 크기를 변경할 수 없습니다."
        ),
        "crop" => ensure!(item.crop_confirmed, "가운데 자르기 승인이 필요합니다."),
        "pad" => (),
        _ => anyhow::bail!("잘못된 크기 변경 방식입니다."),
    }
    if item.mask.is_some() {
        let proof = item
            .mask_rights
            .as_ref()
            .context("RIGHTS_BLOCKED · 마스크 출처와 사용 근거가 필요합니다.")?;
        ensure!(
            text_ok(&proof.origin) && text_ok(&proof.evidence) && proof.attribution.len() <= 4000,
            "RIGHTS_BLOCKED · 마스크 출처와 사용 근거가 필요합니다."
        );
        ensure!(
            item.edge_confirmed,
            "흰색·검은색 배경에서 마스크 가장자리를 확인하세요."
        );
    }
    Ok(())
}

fn apply_mask(image: &mut RgbaImage, encoded: &str) -> Result<Vec<u8>> {
    ensure!(encoded.len() <= 16 * 1024 * 1024, "마스크 크기 초과");
    let bytes = STANDARD.decode(encoded).context("마스크 전송 오류")?;
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(image.width());
    limits.max_image_height = Some(image.height());
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let mask = reader
        .decode()
        .context("마스크 PNG 디코딩 실패")?
        .into_rgba8();
    ensure!(
        mask.dimensions() == image.dimensions(),
        "마스크 해상도가 원본과 다릅니다."
    );
    for (p, m) in image.pixels_mut().zip(mask.pixels()) {
        let [r, g, b, a] = m.0;
        ensure!(
            r == g && r == b && a == 255,
            "마스크는 불투명한 회색조 PNG여야 합니다."
        );
        p[3] = r;
        if r == 0 {
            *p = Rgba([0, 0, 0, 0]);
        }
    }
    alpha_check(image)?;
    Ok(bytes)
}

fn alpha_check(image: &RgbaImage) -> Result<()> {
    ensure!(
        image.pixels().any(|p| p[3] == 0) && image.pixels().any(|p| p[3] == 255),
        "마스크에 완전한 투명·불투명 영역이 모두 필요합니다."
    );
    Ok(())
}

fn transform(mut image: RgbaImage, item: &Item) -> Result<Vec<u8>> {
    let (w, h) = (item.width, item.height);
    let transparent = item.mask.is_some();
    if !transparent {
        for p in image.pixels_mut() {
            p[3] = 255;
        }
    }
    if image.dimensions() != (w, h) {
        let (iw, ih) = image.dimensions();
        if item.fit == "crop" {
            // Crop first so extreme aspect ratios cannot create oversized intermediate images.
            let cw = (ih * w / h).clamp(1, iw);
            let ch = (iw * h / w).clamp(1, ih);
            image = imageops::crop_imm(&image, (iw - cw) / 2, (ih - ch) / 2, cw, ch).to_image();
        }
        let (rw, rh) = if item.fit == "pad" {
            ((iw * h / ih).clamp(1, w), (ih * w / iw).clamp(1, h))
        } else {
            (w, h)
        };
        // Premultiply alpha while filtering to avoid a dark rim at the mask boundary.
        if transparent {
            for p in image.pixels_mut() {
                let a = u16::from(p[3]);
                for c in &mut p.0[..3] {
                    *c = ((u16::from(*c) * a + 127) / 255) as u8;
                }
            }
        }
        let mut scaled = imageops::resize(&image, rw, rh, FilterType::Lanczos3);
        if transparent {
            for p in scaled.pixels_mut() {
                let a = u32::from(p[3]);
                for c in &mut p.0[..3] {
                    *c = (u32::from(*c) * 255 + a / 2)
                        .checked_div(a)
                        .unwrap_or(0)
                        .min(255) as u8;
                }
            }
        }
        if (rw, rh) != (w, h) {
            let mut canvas =
                RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, if transparent { 0 } else { 255 }]));
            imageops::replace(
                &mut canvas,
                &scaled,
                ((w - rw) / 2).into(),
                ((h - rh) / 2).into(),
            );
            image = canvas;
        } else {
            image = scaled;
        }
    }
    if transparent {
        alpha_check(&image)?;
    }
    // Creating fresh buffers discards EXIF, PNG text, XMP, private ICC and workflow data.
    let mut pixels = DynamicImage::ImageRgba8(image);
    if !transparent {
        pixels = DynamicImage::ImageRgb8(pixels.into_rgb8());
    }
    let mut bytes = Cursor::new(Vec::new());
    let format = if item.format == "png" {
        ImageFormat::Png
    } else {
        ImageFormat::WebP
    };
    pixels.write_to(&mut bytes, format)?;
    let bytes = bytes.into_inner();
    let result = image::load_from_memory_with_format(&bytes, format)?;
    ensure!(
        result.width() == w && result.height() == h && result.as_bytes() == pixels.as_bytes(),
        "무손실 출력 검증 실패"
    );
    Ok(bytes)
}

fn check_version(job: &Job) -> Result<()> {
    ensure!(
        job.trashed_at.is_none(),
        "휴지통에 있는 원본 또는 기준본은 납품할 수 없습니다."
    );
    let output = job.output.as_ref().context("생성 원본 정보 누락")?;
    ensure!(
        output.model_hash == WEIGHTS[0].sha && output.graph_hash == crate::graph_hash_for_job(job),
        "VERSION_MISMATCH · 현재 검토한 가중치 또는 그래프와 원본 버전이 다릅니다."
    );
    Ok(())
}

fn mask_audit(studio: &Studio, pid: &str, digest: &str, item: &Item) -> Result<Value> {
    let rights = studio.mask_rights(pid, digest)?;
    ensure!(
        rights.blockers.is_empty(),
        "RIGHTS_BLOCKED · {}",
        rights.blockers.join(" / ")
    );
    let decision = &rights.sources[0].history[0].input;
    ensure!(
        item.mask_rights
            .as_ref()
            .is_some_and(|proof| decision.origin == proof.origin
                && decision.evidence == proof.evidence
                && decision.attribution == proof.attribution),
        "RIGHTS_BLOCKED · 마스크 검토 기록이 바뀌었습니다. 다시 확인하세요."
    );
    Ok(serde_json::to_value(rights)?)
}

fn record(studio: &Studio, pid: &str, job: &Job) -> Result<Value> {
    check_version(job)?;
    let rights = studio.rights(pid, &job.id)?;
    ensure!(
        rights.blockers.is_empty(),
        "RIGHTS_BLOCKED · {}",
        rights.blockers.join(" / ")
    );
    let reviews = studio.reviews(pid, &job.id)?;
    ensure!(
        job.state == "succeeded"
            && reviews
                .first()
                .is_some_and(|r| r.input.status == "approved"),
        "최종 채택한 실제 생성본만 납품할 수 있습니다."
    );
    Ok(json!({"rights":rights,"reviews":reviews}))
}

fn publish_file(zip: &mut ZipWriter<File>, dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut file = File::create_new(dir.join(name))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    zip.start_file(
        name,
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )?;
    zip.write_all(bytes)?;
    Ok(())
}

/// Export to an unused directory. No partially written artifact is published.
pub fn deliver(studio: &Studio, pid: &str, request: Delivery) -> Result<PathBuf> {
    ensure!(
        safe_name(&request.name) && text_ok(&request.actor) && request.actor.chars().count() <= 100,
        "납품 이름과 담당자를 확인하세요."
    );
    ensure!(
        (1..=100).contains(&request.items.len()),
        "한 번에 1~100개만 내보낼 수 있습니다."
    );
    let exports = studio.project_dir(pid)?.join("exports");
    let target = exports.join(&request.name);
    let unique = || -> Result<()> {
        for entry in fs::read_dir(&exports)? {
            ensure!(
                !entry?
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&request.name),
                "기존 출력 폴더와 이름이 중복됩니다."
            );
        }
        Ok(())
    };
    unique()?;
    let temp = tempfile::Builder::new()
        .prefix("deliver-")
        .tempdir_in(studio.staging_dir(pid)?)?;
    let public = temp.path().join("delivery");
    let private = temp.path().join("private");
    fs::create_dir(&public)?;
    fs::create_dir(&private)?;
    let mut zip = ZipWriter::new(File::create_new(temp.path().join("delivery.zip"))?);
    let mut seen = HashSet::new();
    let mut credits = BTreeSet::new();
    let mut assets = Vec::new();
    let mut internal = Vec::new();
    for item in &request.items {
        ensure!(
            seen.insert(item.name.to_ascii_lowercase()),
            "중복된 에셋 키가 있습니다."
        );
        let job = studio.job(pid, &item.job_id)?;
        validate(item, &job)?;
        let audit = record(studio, pid, &job)?;
        for source in audit["rights"]["sources"]
            .as_array()
            .context("권리 기록 오류")?
        {
            if let Some(name) = source["history"][0]["attribution"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
            {
                credits.insert(name.trim().to_owned());
            }
        }
        // The rights audit above rejects cycles. Content and style can share
        // ancestors, so verify each original and each registered file once.
        let mut pending = vec![job.clone()];
        let mut visited = HashSet::from([job.id.clone()]);
        let mut files = HashSet::new();
        let mut refs = Vec::new();
        while let Some(current) = pending.pop() {
            if current.id != job.id {
                check_version(&current)?;
                media::checked(studio, pid, &current)?;
            }
            for rid in current.reference_ids() {
                if !files.insert(rid.to_owned()) {
                    continue;
                }
                let reference = crate::reference::checked(studio, pid, rid)?.0;
                if let Some(parent) = &reference.parent_job_id
                    && visited.insert(parent.clone())
                {
                    pending.push(studio.job(pid, parent)?);
                }
                refs.push(reference);
            }
        }
        let raw = media::checked(studio, pid, &job)?;
        let mut image = media::decode(&raw, &job)?.into_rgba8();
        let mut mask_hash = None;
        if let Some(encoded) = &item.mask {
            let bytes = apply_mask(&mut image, encoded)?;
            mask_hash = Some(hash(&bytes));
            fs::write(private.join(format!("{}.mask.png", item.name)), bytes)?;
            if let Some(rights) = &item.mask_rights
                && !rights.attribution.trim().is_empty()
            {
                credits.insert(rights.attribution.trim().to_owned());
            }
        }
        let bytes = transform(image, item)?;
        let mask_review = mask_hash
            .as_deref()
            .map(|digest| mask_audit(studio, pid, digest, item))
            .transpose()?;
        let filename = format!("{}.{}", item.name, item.format);
        publish_file(&mut zip, &public, &filename, &bytes)?;
        assets.push(
            json!({"key":item.name,"file":filename,"width":item.width,"height":item.height,
            "pivot":item.pivot,"origin":"top_left","alpha":item.mask.is_some()}),
        );
        internal.push(json!({"job":job,"item":item,"audit":audit,"referenceChain":refs,"maskSha256":mask_hash,"maskAudit":mask_review,"outputSha256":hash(&bytes)}));
    }
    let manifest = serde_json::to_vec_pretty(&json!({"schema_version":1,"assets":assets}))?;
    publish_file(&mut zip, &public, "manifest.json", &manifest)?;
    if !credits.is_empty() {
        let text = credits.into_iter().collect::<Vec<_>>().join("\n");
        publish_file(&mut zip, &public, "credits.txt", text.as_bytes())?;
    }
    zip.finish()?.sync_all()?;
    let log = json!({"actor":request.actor,"at":SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
        "manifestSha256":hash(&manifest),"assets":internal,
        "weights":WEIGHTS.iter().map(|w|json!({"name":w.name,"sha256":w.sha})).collect::<Vec<_>>()});
    serde_json::to_writer_pretty(File::create_new(private.join("record.json"))?, &log)?;
    studio.with_publication_lock(pid, || -> Result<()> {
        for (item, snapshot) in request.items.iter().zip(&internal) {
            let current = studio.job(pid, &item.job_id)?;
            if let Some(digest) = snapshot["maskSha256"].as_str() {
                ensure!(
                    mask_audit(studio, pid, digest, item)? == snapshot["maskAudit"],
                    "마스크 검토 기록이 바뀌었습니다."
                );
            }
            ensure!(
                record(studio, pid, &current)? == snapshot["audit"],
                "검수 또는 권리 상태가 바뀌었습니다. 다시 확인하세요."
            );
        }
        ensure!(
            studio.project_dir(pid)?.join("exports") == exports,
            "출력 경로가 변경되었습니다."
        );
        unique()?;
        fs::rename(temp.path(), &target)?;
        Ok(())
    })??;
    Ok(target)
}
