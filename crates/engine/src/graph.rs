use crate::weights::hash;
use anyhow::{Context, Result, ensure};
use gameart_studio::{Job, MAX_REFERENCE_AXIS, PortraitCrop, is_rear_view};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

struct Workflow {
    api: &'static str,
    manifest: &'static str,
    output: &'static str,
}
const TEXT: Workflow = Workflow {
    api: include_str!("../../../workflows/text_v1.json"),
    manifest: include_str!("../../../workflows/text_v1.manifest.json"),
    output: "78",
};
const EDIT: Workflow = Workflow {
    api: include_str!("../../../workflows/edit_v1.json"),
    manifest: include_str!("../../../workflows/edit_v1.manifest.json"),
    output: "9",
};
const EDIT_LOW_MEMORY: Workflow = Workflow {
    api: include_str!("../../../workflows/edit_low_memory_v1.json"),
    manifest: include_str!("../../../workflows/edit_low_memory_v1.manifest.json"),
    output: "9",
};
const TRANSFORM: &str = "77";
const HORIZONTAL: &str = "y-axis: horizontally";
const SWATCH_VERSION: &str = "swatches_v1";

/// Stable, versioned server name for a derived style sample. Never overwrite
/// the original, even when the content slot uses exactly the same source.
pub fn swatch_upload_id(id: &str) -> String {
    let hash = Sha256::digest(format!("{SWATCH_VERSION}:{id}"));
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash[..16]);
    Uuid::from_bytes(bytes).to_string()
}

pub(crate) fn upload_ids(job: &Job) -> [Option<String>; 3] {
    let style = |id: &str| {
        if job.use_style_swatches {
            swatch_upload_id(id)
        } else {
            id.to_owned()
        }
    };
    [
        job.reference_id.clone(),
        job.style_reference_id.as_deref().map(style),
        job.secondary_style_reference_id.as_deref().map(style),
    ]
}

#[derive(Clone, Copy)]
enum Transform {
    Portrait(PortraitCrop),
    MirrorRear,
    Identity(PortraitCrop),
}

impl Transform {
    fn for_job(job: &Job) -> Option<Self> {
        if let Some(identity) = &job.identity {
            // Expressions edit only the face crop. The verified full-body
            // reference is the local canvas, never redrawn by the model.
            if identity.mode == "expression" {
                return Some(Self::Portrait(identity.face));
            }
            return Some(Self::Identity(identity.face));
        }
        job.portrait_crop
            .map(Self::Portrait)
            .or(job.mirror_rear.then_some(Self::MirrorRear))
    }

    fn class(self) -> &'static str {
        match self {
            Self::Portrait(_) | Self::Identity(_) => "ImageCrop",
            Self::MirrorRear => "ImageFlip",
        }
    }
}

// Append to both conditioning chains in prompt order. The face crop and
// supplemental style group each use one quarter of the content budget.
fn append_reference(graph: &mut Value, image: &str, [scale, encode, pos, neg]: [&str; 4], mp: f64) {
    graph[scale] = graph["75:80"].clone();
    graph[scale]["inputs"]["image"] = json!([image, 0]);
    graph[scale]["inputs"]["megapixels"] = json!(mp);
    graph[encode] = graph["75:122"].clone();
    graph[encode]["inputs"]["pixels"] = json!([scale, 0]);
    for (id, branch) in [(pos, "positive"), (neg, "negative")] {
        let previous = &graph["75:63"]["inputs"][branch];
        graph[id] = json!({"class_type":"ReferenceLatent",
            "inputs":{"conditioning":previous,"latent":[encode,0]}});
        graph["75:63"]["inputs"][branch] = json!([id, 0]);
    }
}

// The reviewed edit workflow stays byte-for-byte unchanged on disk. Only
// transform the reference upstream of scaling, never the generated pixels.
fn template(workflow: &Workflow, transform: Option<Transform>) -> Value {
    let mut graph: Value = serde_json::from_str(workflow.api).expect("embedded workflow JSON");
    if let Some(transform) = transform {
        let inputs = match transform {
            Transform::Portrait(crop) | Transform::Identity(crop) => json!({
                "image": ["76", 0], "x": crop.x, "y": crop.y,
                "width": crop.size, "height": crop.size
            }),
            Transform::MirrorRear => json!({"image": ["76", 0], "flip_method": HORIZONTAL}),
        };
        graph[TRANSFORM] = json!({"class_type":transform.class(), "inputs":inputs});
        if matches!(transform, Transform::Identity(_)) {
            // Image 1 remains the whole figure. Image 2 comes from the same verified
            // upload, cropped before scaling. ReferenceLatent appends to both chains.
            let mp = graph["75:80"]["inputs"]["megapixels"].as_f64().unwrap() / 4.0;
            append_reference(&mut graph, TRANSFORM, ["78", "79", "80", "81"], mp);
        } else {
            graph["75:80"]["inputs"]["image"] = json!([TRANSFORM, 0]);
        }
    }
    graph
}

#[derive(Clone, Copy, PartialEq)]
enum Styles {
    Base,      // No image or a single input on the existing edit graph.
    Extra,     // Content, then a style reference.
    Pair,      // Two style references alone.
    ExtraPair, // Content, then two style references.
}

impl Styles {
    fn for_job(job: &Job) -> Self {
        match (
            job.reference_id.is_some(),
            job.style_reference_id.is_some(),
            job.secondary_style_reference_id.is_some(),
        ) {
            (true, true, true) => Self::ExtraPair,
            (false, true, true) => Self::Pair,
            (true, true, false) => Self::Extra,
            _ => Self::Base,
        }
    }
}

fn with_style(workflow: &Workflow, transform: Option<Transform>, layout: Styles) -> Value {
    let mut graph = template(workflow, transform);
    if layout == Styles::Base {
        return graph;
    }
    let budget = graph["75:80"]["inputs"]["megapixels"].as_f64().unwrap();
    let mp = match layout {
        Styles::Pair => {
            graph["75:80"]["inputs"]["megapixels"] = json!(budget / 2.0);
            budget / 2.0
        }
        Styles::Extra => budget / 4.0,
        Styles::ExtraPair => budget / 8.0,
        Styles::Base => unreachable!(),
    };
    graph["82"] = graph["76"].clone();
    append_reference(&mut graph, "82", ["83", "84", "85", "86"], mp);
    if layout == Styles::ExtraPair {
        graph["87"] = graph["76"].clone();
        append_reference(&mut graph, "87", ["88", "89", "90", "91"], mp);
    }
    graph
}

// ComfyUI clamps out-of-range coordinates and silently truncates rectangles.
// A square that would be clipped must never reach the server.
fn validate_options(job: &Job) -> Result<()> {
    ensure!(
        !job.use_style_swatches || job.secondary_style_reference_id.is_some(),
        "화풍 조각을 사용하려면 캐릭터와 배경 화풍 이미지가 모두 필요합니다."
    );
    ensure!(
        job.reference_ids()
            .all(|id| Uuid::try_parse(id).is_ok_and(|v| v.to_string() == id)),
        "잘못된 참조 이미지 ID"
    );
    ensure!(
        job.palette_strength <= 100
            && (job.palette_strength == 0 || job.style_reference_id.is_some())
            && (job.secondary_style_reference_id.is_none()
                || (job.style_reference_id.is_some()
                    && job.style_reference_id != job.secondary_style_reference_id)),
        "캐릭터·배경 화풍 이미지와 팔레트 보정 강도를 확인하세요."
    );
    ensure!(
        job.style_reference_id.is_none() || job.project_style,
        "화풍 기준 이미지는 프로젝트 스타일 적용이 필요합니다."
    );
    if let Some(identity) = &job.identity {
        ensure!(
            job.kind == "character"
                && identity.valid_for(&job.view, job.reference_id.as_deref())
                && job.portrait_crop.is_none()
                && job.face_mask.is_none()
                && !job.mirror_rear
                && job.rear_patches.is_empty(),
            "동일 인물 모드의 기준본·얼굴 영역·변형 설정을 확인하세요."
        );
    }
    if let Some(mask) = job.face_mask {
        ensure!(
            mask.valid()
                && job.portrait_crop.is_some()
                && gameart_studio::is_portrait_view(&job.view)
                && job.width == job.height,
            "얼굴 합성은 영역을 지정한 정사각형 캐릭터 초상화에만 적용할 수 있습니다."
        );
    }
    if job.mirror_rear {
        ensure!(
            job.kind == "character"
                && job.reference_id.is_some()
                && is_rear_view(&job.view)
                && job.portrait_crop.is_none(),
            "좌우 반전은 표정용 자르기 없이 캐릭터 후면 참조 이미지에만 적용할 수 있습니다."
        );
    }
    if !job.rear_patches.is_empty() {
        ensure!(
            job.mirror_rear
                && job.rear_patches.len() <= gameart_studio::MAX_REAR_PATCHES
                && job.rear_patches.iter().all(|patch| patch.valid()),
            "장비 보호 영역은 후면 좌우 반전 참조 안에 지정하세요."
        );
    }
    if let Some(crop) = &job.portrait_crop {
        ensure!(
            job.kind == "character"
                && job.reference_id.is_some()
                && crop.fits(MAX_REFERENCE_AXIS, MAX_REFERENCE_AXIS),
            "표정용 자르기 영역은 캐릭터 참조 이미지 내부의 정사각형이어야 합니다."
        );
    }
    Ok(())
}

pub(crate) fn validate_transform(job: &Job, width: u32, height: u32) -> Result<()> {
    validate_options(job)?;
    if let Some(identity) = &job.identity {
        ensure!(
            identity.fits(width, height, job.width, job.height),
            "동일 인물 모드에서 얼굴 영역과 기준본의 가로세로 비율을 확인하세요."
        );
    }
    if let Some(crop) = job.portrait_crop {
        ensure!(
            crop.fits(width, height),
            "얼굴 참조 영역이 기준본을 벗어납니다."
        );
    }
    if !job.rear_patches.is_empty() {
        ensure!(
            gameart_studio::rear_aspect_fits(width, height, job.width, job.height),
            "후면 장비 보호를 사용하려면 기준본과 출력의 가로세로 비율 차이가 3% 이하여야 합니다."
        );
    }
    Ok(())
}

pub(crate) fn has_composite(job: &Job) -> bool {
    job.use_style_swatches || job.palette_strength > 0 || has_protected_regions(job)
}

pub(crate) fn has_protected_regions(job: &Job) -> bool {
    job.face_mask.is_some()
        || !job.rear_patches.is_empty()
        || job
            .identity
            .as_ref()
            .is_some_and(|edit| matches!(edit.mode.as_str(), "outfit" | "expression"))
}

/// The server's intermediate face tile can differ from the saved canvas.
/// Keep reduced requests from allocating a larger latent than the job.
pub(crate) fn server_size(job: &Job) -> (u32, u32) {
    if job
        .identity
        .as_ref()
        .is_some_and(|edit| edit.mode == "expression")
    {
        let side = job
            .width
            .min(job.height)
            .min(if job.low_memory { 512 } else { 768 });
        (side, side)
    } else {
        (job.width, job.height)
    }
}

pub(crate) fn uses_images(job: &Job) -> bool {
    job.reference_id.is_some() || job.style_reference_id.is_some()
}

fn workflow(job: &Job) -> &'static Workflow {
    match (uses_images(job), job.low_memory) {
        (false, _) => &TEXT,
        (true, false) => &EDIT,
        (true, true) => &EDIT_LOW_MEMORY,
    }
}

pub(crate) fn output(job: &Job) -> &'static str {
    workflow(job).output
}

pub(crate) fn node_for(job: &Job, class: &str) -> Option<String> {
    if Transform::for_job(job).is_some_and(|t| t.class() == class) {
        return Some(TRANSFORM.into());
    }
    let manifest: Value = serde_json::from_str(workflow(job).manifest).ok()?;
    manifest["nodes"]
        .as_object()?
        .iter()
        .find_map(|(id, kind)| (kind == class).then(|| id.clone()))
}

pub fn graph_hash() -> String {
    hash(TEXT.api.as_bytes())
}

pub fn edit_graph_hash() -> String {
    hash(EDIT.api.as_bytes())
}

pub fn low_memory_edit_graph_hash() -> String {
    hash(EDIT_LOW_MEMORY.api.as_bytes())
}

/// The variant pins the transform parameters, wiring and local compositing. Keep keys in
/// canonical order even if a consumer enables serde_json's preserve_order.
pub fn graph_hash_for_job(job: &Job) -> String {
    let transform = Transform::for_job(job);
    if transform.is_some() || job.style_reference_id.is_some() {
        let version = match transform {
            Some(Transform::Portrait(_)) => "portrait_v1",
            Some(Transform::MirrorRear) => "rear_mirror_v1",
            Some(Transform::Identity(_)) => "identity_dual_v1",
            None => "style_reference_v1",
        };
        let mut graph = with_style(workflow(job), transform, Styles::for_job(job));
        graph.sort_all_objects();
        let mut recipe = format!("{version}\n{graph}");
        if let Some(edit) = &job.identity {
            // Bind the local preservation recipe as well as the dual input graph.
            recipe.push_str(&format!("\n{}\n{},{}", edit.mode, job.width, job.height));
            if edit.mode == "outfit" {
                recipe.push_str("\nhead_v2_paper_v2_regions_smoothstep6_v1\n");
                recipe.push_str(&serde_json::to_string(&edit.regions).expect("integer rectangles"));
            } else if edit.mode == "expression" {
                let mask = crate::identity::EXPRESSION_MASK;
                recipe.push_str(&format!(
                    "\nexpression_lanczos3_smoothstep80_v1\n{},{},{},{},{}",
                    server_size(job).0,
                    mask.cx,
                    mask.cy,
                    mask.rx,
                    mask.ry
                ));
            }
        }
        if let Some(mask) = job.face_mask {
            recipe.push_str(&format!(
                "\nface_lanczos3_smoothstep80_v1\n{},{},{},{}",
                mask.cx, mask.cy, mask.rx, mask.ry
            ));
        }
        if !job.rear_patches.is_empty() {
            use std::fmt::Write;
            write!(
                recipe,
                "\nrear_lanczos3_mirror_smoothstep4_paper_v2\n{},{}",
                job.width, job.height
            )
            .unwrap();
            for patch in &job.rear_patches {
                write!(recipe, "\n{},{},{},{}", patch.x, patch.y, patch.w, patch.h).unwrap();
            }
        }
        if job.use_style_swatches {
            recipe.push('\n');
            recipe.push_str(SWATCH_VERSION);
        }
        if job.palette_strength > 0 {
            recipe.push_str(&format!("\npalette_oklab_v1\n{}", job.palette_strength));
        }
        hash(recipe.as_bytes())
    } else {
        hash(workflow(job).api.as_bytes())
    }
}

pub(crate) fn check_nodes(info: &Value, version: &str) -> Result<()> {
    check(&TEXT, info, version, None, Styles::Base)
}

pub(crate) fn check_edit_nodes(info: &Value, version: &str) -> Result<()> {
    check(&EDIT, info, version, None, Styles::Base)
}

pub(crate) fn check_low_memory_edit_nodes(info: &Value, version: &str) -> Result<()> {
    check(&EDIT_LOW_MEMORY, info, version, None, Styles::Base)
}

pub(crate) fn check_job_nodes(job: &Job, info: &Value, version: &str) -> Result<()> {
    validate_options(job)?;
    check(
        workflow(job),
        info,
        version,
        Transform::for_job(job),
        Styles::for_job(job),
    )
}

fn check(
    workflow: &Workflow,
    info: &Value,
    version: &str,
    transform: Option<Transform>,
    layout: Styles,
) -> Result<()> {
    let api = with_style(workflow, transform, layout);
    let mut spec: Value = serde_json::from_str(workflow.manifest)?;
    if let Some(transform) = transform {
        let class = transform.class();
        ensure!(info[class].is_object(), "NODE_MISSING · 노드 {class} 누락");
        spec["nodes"][TRANSFORM] = json!(class);
        if matches!(transform, Transform::Identity(_)) {
            for (id, class) in [
                ("78", "ImageScaleToTotalPixels"),
                ("79", "VAEEncode"),
                ("80", "ReferenceLatent"),
                ("81", "ReferenceLatent"),
            ] {
                spec["nodes"][id] = json!(class);
            }
        }
    }
    if layout != Styles::Base {
        for (id, class) in [
            ("82", "LoadImage"),
            ("83", "ImageScaleToTotalPixels"),
            ("84", "VAEEncode"),
            ("85", "ReferenceLatent"),
            ("86", "ReferenceLatent"),
        ] {
            spec["nodes"][id] = json!(class);
        }
    }
    if layout == Styles::ExtraPair {
        for (id, class) in [
            ("87", "LoadImage"),
            ("88", "ImageScaleToTotalPixels"),
            ("89", "VAEEncode"),
            ("90", "ReferenceLatent"),
            ("91", "ReferenceLatent"),
        ] {
            spec["nodes"][id] = json!(class);
        }
    }
    ensure!(
        spec["sha256"] == hash(workflow.api.as_bytes())
            && spec["output"] == workflow.output
            && api[workflow.output]["class_type"] == "SaveImage",
        "그래프 해시 또는 출력 노드 불일치"
    );
    ensure!(
        spec["comfyVersion"] == version,
        "VERSION_MISMATCH · ComfyUI {version} · 호환 버전 {} 필요",
        spec["comfyVersion"]
    );
    for (id, node) in api.as_object().unwrap() {
        let class = node["class_type"].as_str().unwrap();
        ensure!(
            spec["nodes"][id] == class && info[class].is_object(),
            "NODE_MISSING · 노드 {class} 누락"
        );
        let input = &info[class]["input"];
        let required = input["required"]
            .as_object()
            .with_context(|| format!("{class} 입력 정보 누락"))?;
        for key in required.keys() {
            ensure!(
                node["inputs"].get(key).is_some(),
                "{class}.{key} 필수 입력 누락"
            );
        }
        for (key, value) in node["inputs"].as_object().unwrap() {
            let field = required.get(key).unwrap_or(&input["optional"][key]);
            let valid = if class == "LoadImage" && key == "image" {
                // ComfyUI lists only existing top-level files. The uploaded
                // subfolder path is bound and validated after preflight.
                value == ""
                    && field[1]["image_upload"] == true
                    && (field[0].is_array() || field[0] == "COMBO")
            } else if let Some(link) = value.as_array() {
                let parent = api[link[0].as_str().unwrap()]["class_type"]
                    .as_str()
                    .unwrap();
                let kind = &info[parent]["output"][link[1].as_u64().unwrap() as usize];
                !kind.is_null() && kind == &field[0]
            } else if class == "ImageCrop" {
                field[0] == "INT"
                    && value.as_u64().is_some_and(|v| {
                        field[1]["min"].as_u64().is_none_or(|min| v >= min)
                            && field[1]["max"].as_u64().is_none_or(|max| v <= max)
                    })
            } else if class == "ImageFlip" && !field[0].is_array() && field[0] != "COMBO" {
                false // A plain string schema cannot confirm a supported axis.
            } else if let Some(options) = field[0]
                .as_array()
                .or_else(|| field[1]["options"].as_array())
            {
                options.contains(value)
            } else {
                match field[0].as_str() {
                    Some("STRING") => value.is_string(),
                    Some("INT") => value.is_i64() || value.is_u64(),
                    Some("FLOAT") => value.as_f64().is_some_and(|v| {
                        field[1]["min"].as_f64().is_none_or(|min| v >= min)
                            && field[1]["max"].as_f64().is_none_or(|max| v <= max)
                    }),
                    _ => false,
                }
            };
            ensure!(
                valid,
                "{class}.{key} · 입력 유형 또는 선택 목록 불일치 ({value})"
            );
        }
    }
    ensure!(
        info["SaveImage"]["output_node"] == true,
        "SaveImage 출력 미지원"
    );
    Ok(())
}

pub(crate) fn prefix(job: &Job) -> String {
    format!("gameart/{}_{}", job.id, job.attempt)
}

pub(crate) fn matches_reference(api: &Value, job: &Job) -> bool {
    if validate_options(job).is_err() {
        return false;
    }
    let layout = Styles::for_job(job);
    if api.get("82").is_some() != (layout != Styles::Base)
        || api.get("87").is_some() != (layout == Styles::ExtraPair)
    {
        return false;
    }
    if !uses_images(job) {
        return api["76"]["class_type"] != "LoadImage";
    }
    // File uploads are deduplicated, but each role retains its own graph slot.
    let slots = upload_ids(job).into_iter().flatten();
    for (id, node) in slots.zip(["76", "82", "87"]) {
        if api[node]["class_type"] != "LoadImage"
            || api[node]["inputs"]["image"] != format!("gameart/{id}.png")
        {
            return false;
        }
    }
    if job.style_reference_id.is_some()
        && (api["75:74"]["inputs"]["text"] != job.prompt
            || api["75:73"]["inputs"]["noise_seed"].as_u64() != job.seed.parse().ok())
    {
        return false;
    }
    // ComfyUI coerces FLOAT literals and may add runtime metadata. Bind both
    // the actual reference scale and its wiring on recovery or cancellation.
    let expected = with_style(workflow(job), Transform::for_job(job), layout);
    let same_scale = |id: &str| {
        let scale = &api[id]["inputs"];
        let expected_scale = &expected[id]["inputs"];
        scale["megapixels"].as_f64() == expected_scale["megapixels"].as_f64()
            && scale["resolution_steps"] == expected_scale["resolution_steps"]
            && scale["upscale_method"] == expected_scale["upscale_method"]
    };
    let (width, height) = server_size(job);
    same_scale("75:80")
        && (expected.get("78").is_none() || same_scale("78"))
        && (layout == Styles::Base || same_scale("83"))
        && (layout != Styles::ExtraPair || same_scale("88"))
        && api.get(TRANSFORM).is_some() == expected.get(TRANSFORM).is_some()
        && api[TRANSFORM]["inputs"] == expected[TRANSFORM]["inputs"]
        && ["75:62", "75:66"]
            .iter()
            .all(|id| api[id]["inputs"]["width"] == width && api[id]["inputs"]["height"] == height)
        && expected.as_object().unwrap().iter().all(|(id, node)| {
            api[id]["class_type"] == node["class_type"]
                && node["inputs"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .all(|(key, input)| !input.is_array() || api[id]["inputs"][key] == *input)
        })
}

#[cfg(test)]
pub(crate) fn build(job: &Job, uploaded: Option<&str>) -> Result<Value> {
    build_with_style(job, uploaded, None)
}

#[cfg(test)]
pub(crate) fn build_with_style(
    job: &Job,
    uploaded: Option<&str>,
    style: Option<&str>,
) -> Result<Value> {
    build_with_styles(job, uploaded, style, None)
}

pub(crate) fn build_with_styles(
    job: &Job,
    uploaded: Option<&str>,
    style: Option<&str>,
    secondary: Option<&str>,
) -> Result<Value> {
    ensure!(
        job.reference_id.is_some() == uploaded.is_some()
            && job.style_reference_id.is_some() == style.is_some()
            && job.secondary_style_reference_id.is_some() == secondary.is_some(),
        "참조 이미지와 작업 유형이 일치하지 않습니다."
    );
    validate_options(job)?;
    let workflow = workflow(job);
    let mut graph = with_style(workflow, Transform::for_job(job), Styles::for_job(job));
    let manifest: Value = serde_json::from_str(workflow.manifest)?;
    let seed = job.seed.parse::<u64>()?;
    ensure!(
        Uuid::try_parse(&job.id)?.to_string() == job.id && job.mode == "real",
        "잘못된 생성 작업"
    );
    ensure!(
        [job.width, job.height]
            .iter()
            .all(|v| (512..=1536).contains(v) && v % 16 == 0)
            && job.width * job.height <= 1_572_864
            && (1..=4000).contains(&job.prompt.chars().count()),
        "생성 범위 오류"
    );
    let mut patch = |key: &str, value: Value| -> Result<()> {
        let rule = &manifest["patches"][key];
        let node = rule[0].as_str().context("그래프 노드 누락")?;
        let input = rule[1].as_str().context("그래프 입력 키 누락")?;
        let target = graph[node]["inputs"]
            .get_mut(input)
            .context("유효하지 않은 그래프 입력")?;
        *target = value;
        Ok(())
    };
    patch("prompt", json!(job.prompt))?;
    patch("seed", json!(seed))?;
    let (width, height) = server_size(job);
    patch("width", json!(width))?;
    patch("height", json!(height))?;
    patch("prefix", json!(prefix(job)))?;
    if let Some(path) = uploaded.or(style) {
        patch("reference", json!(path))?;
        patch("schedulerWidth", json!(width))?;
        patch("schedulerHeight", json!(height))?;
        for (path, node) in [uploaded, style, secondary]
            .into_iter()
            .flatten()
            .skip(1)
            .zip(["82", "87"])
        {
            graph[node]["inputs"]["image"] = json!(path);
        }
        ensure!(
            matches_reference(&graph, job),
            "잘못된 참조 이미지 업로드 경로"
        );
    }
    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        serde_json::from_value(json!({
            "id": Uuid::new_v4().to_string(), "batchId": Uuid::new_v4().to_string(),
            "kind": "character", "mode": "real", "version": 1, "view": "",
            "seed": u64::MAX.to_string(), "prompt": "Keep the face. Change the coat to blue.",
            "width": 832, "height": 1216, "state": "submitting", "sequence": 1,
            "attempt": 2, "createdAt": 1, "referenceId": Uuid::new_v4().to_string(),
        }))
        .unwrap()
    }

    fn portrait() -> Job {
        Job {
            view: "Head and shoulders portrait with a gentle smile.".into(),
            portrait_crop: Some(PortraitCrop {
                x: 117,
                y: 39,
                size: 287,
            }),
            ..job()
        }
    }

    fn rear() -> Job {
        Job {
            view: "Full-body rear view, facing away from the viewer.".into(),
            mirror_rear: true,
            ..job()
        }
    }

    fn identity_job() -> Job {
        let mut j = job();
        j.identity = Some(gameart_studio::Identity {
            anchor_id: j.reference_id.clone().unwrap(),
            mode: "pose".into(),
            face: PortraitCrop {
                x: 312,
                y: 32,
                size: 224,
            },
            regions: vec![],
        });
        j
    }

    #[test]
    fn identity_graph_retains_full_body_and_chains_face_on_both_branches() {
        let mut j = identity_job();
        let path = format!("gameart/{}.png", j.reference_id.as_ref().unwrap());
        let pose = graph_hash_for_job(&j);
        assert_ne!(pose, edit_graph_hash());
        for low in [false, true] {
            j.low_memory = low;
            let g = build(&j, Some(&path)).unwrap();
            validate_transform(&j, 832, 1216).unwrap();
            assert_eq!(g["75:80"]["inputs"]["image"], json!(["76", 0]));
            assert_eq!(
                g["77"]["inputs"],
                json!({"image":["76",0],"width":224,"height":224,"x":312,"y":32})
            );
            assert_eq!(g["78"]["inputs"]["image"], json!(["77", 0]));
            assert_eq!(
                g["78"]["inputs"]["megapixels"],
                if low { 0.125 } else { 0.25 }
            );
            assert_eq!(g["79"]["inputs"]["pixels"], json!(["78", 0]));
            for (branch, end, start) in [("positive", "80", "75:123"), ("negative", "81", "75:121")]
            {
                assert_eq!(g["75:63"]["inputs"][branch], json!([end, 0]));
                assert_eq!(
                    g[end]["inputs"],
                    json!({"conditioning":[start,0],"latent":["79",0]})
                );
                assert_eq!(g[start]["inputs"]["latent"], json!(["75:122", 0]));
            }
            for (field, bad) in [
                ("/78/inputs/megapixels", json!(1)),
                ("/77/inputs/x", json!(311)),
                ("/81/inputs/conditioning", json!(["75:82", 0])),
                ("/80/inputs/latent", json!(["75:122", 0])),
                ("/75:80/inputs/image", json!(["77", 0])),
            ] {
                let mut altered = g.clone();
                *altered.pointer_mut(field).unwrap() = bad;
                assert!(!matches_reference(&altered, &j));
            }
        }
        assert_ne!(pose, graph_hash_for_job(&j));
        j.low_memory = false;
        assert!(!has_composite(&j));
        j.identity.as_mut().unwrap().mode = "outfit".into();
        let outfit = graph_hash_for_job(&j);
        assert_ne!(pose, outfit);
        assert!(has_composite(&j));
        j.identity
            .as_mut()
            .unwrap()
            .regions
            .push(gameart_studio::RearPatch {
                x: 200,
                y: 210,
                w: 600,
                h: 600,
            });
        assert_ne!(outfit, graph_hash_for_job(&j));
        assert!(validate_transform(&j, 512, 748).is_err());
        assert!(validate_transform(&j, 832, 1024).is_err());
        j.identity.as_mut().unwrap().anchor_id = Uuid::new_v4().to_string();
        assert!(build(&j, Some(&path)).is_err());
    }

    #[test]
    fn expression_uses_a_single_square_tile_and_binds_final_canvas_on_recovery() {
        let mut j = identity_job();
        j.identity.as_mut().unwrap().mode = "expression".into();
        j.view = gameart_studio::CHARACTER_VIEWS[4].into();
        let path = format!("gameart/{}.png", j.reference_id.as_ref().unwrap());
        for (low, side) in [(false, 768), (true, 512)] {
            j.low_memory = low;
            let g = build(&j, Some(&path)).unwrap();
            assert!(has_composite(&j));
            assert_eq!(g["75:80"]["inputs"]["image"], json!(["77", 0]));
            assert_eq!(
                g["77"]["inputs"],
                json!({"image":["76",0],"width":224,"height":224,"x":312,"y":32})
            );
            assert!(g.get("78").is_none());
            assert!(matches_reference(&g, &j));
            for id in ["75:62", "75:66"] {
                assert_eq!(g[id]["inputs"]["width"], side);
                assert_eq!(g[id]["inputs"]["height"], side);
                let mut altered = g.clone();
                altered[id]["inputs"]["height"] = json!(j.height);
                assert!(!matches_reference(&altered, &j));
            }
            let mut other = j.clone();
            other.height -= 16;
            assert_eq!(server_size(&other), server_size(&j));
            assert_ne!(graph_hash_for_job(&j), graph_hash_for_job(&other));
            let style = Uuid::new_v4().to_string();
            let styled = Job {
                project_style: true,
                style_reference_id: Some(style.clone()),
                ..j.clone()
            };
            let style_path = format!("gameart/{style}.png");
            let with = build_with_style(&styled, Some(&path), Some(&style_path)).unwrap();
            assert_eq!(with["75:80"]["inputs"]["image"], json!(["77", 0]));
            assert_eq!(with["82"]["inputs"]["image"], style_path);
            assert!(with.get("78").is_none());
            assert_eq!(with["85"]["inputs"]["conditioning"], json!(["75:123", 0]));
            assert_ne!(graph_hash_for_job(&styled), graph_hash_for_job(&j));
            assert!(!matches_reference(&with, &j));
            j.low_memory = !low;
            assert!(!matches_reference(&g, &j));
        }
        j.width = 592;
        assert_eq!(server_size(&j), (592, 592));
        j.view = "Full body, running pose with natural balance.".into();
        assert!(build(&j, Some(&path)).is_err());
    }

    #[test]
    fn project_image_uses_reviewed_edit_graph_and_never_falls_back_to_text() {
        for low_memory in [false, true] {
            let mut content = job();
            content.low_memory = low_memory;
            let reference = content.reference_id.clone();
            let style = Job {
                reference_id: None,
                project_style: true,
                style_reference_id: reference.clone(),
                ..content.clone()
            };
            let path = format!("gameart/{}.png", reference.unwrap());
            let graph = build_with_style(&style, None, Some(&path)).unwrap();
            assert_eq!(graph, build(&content, Some(&path)).unwrap());
            assert_eq!(output(&style), "9");
            assert!(matches_reference(&graph, &style));
            assert!(!has_composite(&style));
            assert_ne!(graph_hash_for_job(&style), graph_hash_for_job(&content));
            assert!(build_with_style(&style, None, None).is_err());
            assert!(build_with_style(&style, Some(&path), None).is_err());
            assert!(build_with_style(&style, None, Some("../other.png")).is_err());
            let mut changed = style.clone();
            changed.low_memory = !low_memory;
            assert_ne!(graph_hash_for_job(&style), graph_hash_for_job(&changed));
            assert!(!matches_reference(&graph, &changed));
            let mut changed = style.clone();
            changed.prompt = "Some other subject".into();
            assert!(!matches_reference(&graph, &changed));
            changed = style.clone();
            changed.style_reference_id = None;
            assert!(!matches_reference(&graph, &changed));
            assert!(!matches_reference(&build(&changed, None).unwrap(), &style));
            changed = style.clone();
            changed.project_style = false;
            assert!(build_with_style(&changed, None, Some(&path)).is_err());
        }
    }

    #[test]
    fn two_styles_share_one_budget_and_each_has_its_own_reference_latent() {
        let first = Uuid::new_v4().to_string();
        let second = Uuid::new_v4().to_string();
        let person = format!("gameart/{first}.png");
        let place = format!("gameart/{second}.png");
        for low in [false, true] {
            let paired = Job {
                reference_id: None,
                project_style: true,
                style_reference_id: Some(first.clone()),
                secondary_style_reference_id: Some(second.clone()),
                low_memory: low,
                ..job()
            };
            let g = build_with_styles(&paired, None, Some(&person), Some(&place)).unwrap();
            assert!(matches_reference(&g, &paired));
            assert_eq!(g["76"]["inputs"]["image"], person);
            assert_eq!(g["82"]["inputs"]["image"], place);
            for id in ["75:80", "83"] {
                assert_eq!(g[id]["inputs"]["megapixels"], if low { 0.25 } else { 0.5 });
            }
            assert_eq!(g["83"]["inputs"]["image"], json!(["82", 0]));
            assert_eq!(g["84"]["inputs"]["pixels"], json!(["83", 0]));
            for (id, previous, branch) in
                [("85", "75:123", "positive"), ("86", "75:121", "negative")]
            {
                assert_eq!(g[id]["inputs"]["conditioning"], json!([previous, 0]));
                assert_eq!(g[id]["inputs"]["latent"], json!(["84", 0]));
                assert_eq!(g["75:63"]["inputs"][branch], json!([id, 0]));
            }
            assert!(build_with_style(&paired, None, Some(&person)).is_err());
            assert!(build_with_styles(&paired, None, Some(&place), Some(&person)).is_err());
            let mut changed = paired.clone();
            changed.secondary_style_reference_id = None;
            assert!(!matches_reference(&g, &changed));
            assert_ne!(graph_hash_for_job(&paired), graph_hash_for_job(&changed));
            for (node, value) in [
                ("/83/inputs/megapixels", json!(1)),
                ("/75:80/inputs/megapixels", json!(1)),
                ("/82/inputs/image", json!(person)),
                ("/86/inputs/conditioning", json!(["75:82", 0])),
            ] {
                let mut altered = g.clone();
                *altered.pointer_mut(node).unwrap() = value;
                assert!(!matches_reference(&altered, &paired));
            }
        }
    }

    #[test]
    fn swatches_are_bound_to_new_server_slots_and_keep_shared_content_intact() {
        let mut pair = Job {
            reference_id: None,
            project_style: true,
            style_reference_id: Some(Uuid::new_v4().to_string()),
            secondary_style_reference_id: Some(Uuid::new_v4().to_string()),
            ..job()
        };
        let [a, b] = [
            pair.style_reference_id.clone().unwrap(),
            pair.secondary_style_reference_id.clone().unwrap(),
        ];
        let paths = [&a, &b].map(|id| format!("gameart/{id}.png"));
        let swatches = [&a, &b].map(|id| format!("gameart/{}.png", swatch_upload_id(id)));
        assert_ne!(paths, swatches);
        for shared in [false, true] {
            pair.reference_id = shared.then(|| a.clone());
            let content = shared.then_some(paths[0].as_str());
            let graph =
                build_with_styles(&pair, content, Some(&paths[0]), Some(&paths[1])).unwrap();
            let sampled = Job {
                use_style_swatches: true,
                ..pair.clone()
            };
            assert_ne!(graph_hash_for_job(&sampled), graph_hash_for_job(&pair));
            assert!(has_composite(&sampled));
            assert!(!matches_reference(&graph, &sampled));
            let changed =
                build_with_styles(&sampled, content, Some(&swatches[0]), Some(&swatches[1]))
                    .unwrap();
            assert!(matches_reference(&changed, &sampled));
            assert!(!matches_reference(&changed, &pair));
            assert!(
                build_with_styles(&sampled, content, Some(&paths[0]), Some(&swatches[1])).is_err()
            );
            if shared {
                assert_eq!(changed["76"]["inputs"]["image"], paths[0]);
                assert_eq!(changed["82"]["inputs"]["image"], swatches[0]);
                assert_eq!(changed["87"]["inputs"]["image"], swatches[1]);
            } else {
                assert_eq!(changed["76"]["inputs"]["image"], swatches[0]);
                assert_eq!(changed["82"]["inputs"]["image"], swatches[1]);
            }
        }
        pair.use_style_swatches = true;
        pair.secondary_style_reference_id = None;
        assert!(validate_options(&pair).is_err());
    }

    #[test]
    fn multiple_style_slots_keep_content_face_and_transform_order() {
        let first = Uuid::new_v4().to_string();
        let second = Uuid::new_v4().to_string();
        let person = format!("gameart/{first}.png");
        let place = format!("gameart/{second}.png");
        let mut expression = identity_job();
        expression.identity.as_mut().unwrap().mode = "expression".into();
        expression.view = gameart_studio::CHARACTER_VIEWS[4].into();
        for mut base_job in [job(), portrait(), rear(), identity_job(), expression] {
            let content = format!("gameart/{}.png", base_job.reference_id.as_ref().unwrap());
            for low in [false, true] {
                base_job.low_memory = low;
                let base = build(&base_job, Some(&content)).unwrap();
                let paired = Job {
                    project_style: true,
                    style_reference_id: Some(first.clone()),
                    secondary_style_reference_id: Some(second.clone()),
                    ..base_job.clone()
                };
                let g = build_with_styles(&paired, Some(&content), Some(&person), Some(&place))
                    .unwrap();
                for node in ["76", "77", "78", "79", "80", "81", "75:80", "75:122"] {
                    assert_eq!(g[node], base[node]);
                }
                assert_eq!(g["82"]["inputs"]["image"], person);
                assert_eq!(g["87"]["inputs"]["image"], place);
                for id in ["83", "88"] {
                    assert_eq!(
                        g[id]["inputs"]["megapixels"],
                        if low { 0.0625 } else { 0.125 }
                    );
                }
                for (first, second, branch) in [("85", "90", "positive"), ("86", "91", "negative")]
                {
                    assert_eq!(
                        g[first]["inputs"]["conditioning"],
                        base["75:63"]["inputs"][branch]
                    );
                    assert_eq!(g[second]["inputs"]["conditioning"], json!([first, 0]));
                    assert_eq!(g[second]["inputs"]["latent"], json!(["89", 0]));
                    assert_eq!(g["75:63"]["inputs"][branch], json!([second, 0]));
                }
                let mut broken = g.clone();
                broken["87"]["inputs"]["image"] = json!(person);
                assert!(!matches_reference(&broken, &paired));
                assert!(
                    build_with_styles(&paired, Some(&content), Some(&place), Some(&person))
                        .is_err()
                );
            }
        }
    }

    #[test]
    fn local_palette_correction_binds_the_recipe_but_preserves_the_server_prompt() {
        let style = Uuid::new_v4().to_string();
        let path = format!("gameart/{style}.png");
        let mut j = Job {
            reference_id: None,
            project_style: true,
            style_reference_id: Some(style.clone()),
            ..job()
        };
        let server = build_with_style(&j, None, Some(&path)).unwrap();
        let original = graph_hash_for_job(&j);
        assert!(!has_composite(&j));
        j.palette_strength = 50;
        assert!(has_composite(&j));
        assert!(!has_protected_regions(&j));
        assert_eq!(server, build_with_style(&j, None, Some(&path)).unwrap());
        let corrected = graph_hash_for_job(&j);
        assert_ne!(original, corrected);
        j.palette_strength = 100;
        assert_ne!(corrected, graph_hash_for_job(&j));
        j.palette_strength = 101;
        assert!(build_with_style(&j, None, Some(&path)).is_err());
        j.palette_strength = 100;
        j.style_reference_id = None;
        assert!(build(&j, None).is_err());
        j.secondary_style_reference_id = Some(style.clone());
        assert!(build_with_styles(&j, None, None, Some(&path)).is_err());
        j.style_reference_id = Some(style);
        assert!(build_with_styles(&j, None, Some(&path), Some(&path)).is_err());
    }

    #[test]
    fn style_is_last_without_replacing_crop_flip_face_or_content() {
        let id = Uuid::new_v4().to_string();
        let style = format!("gameart/{id}.png");
        for mut j in [job(), portrait(), rear(), identity_job()] {
            let content = format!("gameart/{}.png", j.reference_id.as_ref().unwrap());
            for low in [false, true] {
                j.low_memory = low;
                let base = build(&j, Some(&content)).unwrap();
                let styled = Job {
                    project_style: true,
                    style_reference_id: Some(id.clone()),
                    ..j.clone()
                };
                let graph = build_with_style(&styled, Some(&content), Some(&style)).unwrap();
                assert_ne!(graph_hash_for_job(&j), graph_hash_for_job(&styled));
                assert!(!matches_reference(&base, &styled));
                assert!(!matches_reference(&graph, &j));
                assert!(matches_reference(&graph, &styled));
                assert!(build_with_style(&styled, Some(&style), Some(&content)).is_err());
                assert!(build_with_style(&styled, Some(&content), None).is_err());
                assert_eq!(graph["76"]["inputs"]["image"], content);
                assert_eq!(graph["82"]["inputs"]["image"], style);
                assert_eq!(graph["83"]["inputs"]["image"], json!(["82", 0]));
                assert_eq!(
                    graph["83"]["inputs"]["megapixels"],
                    if low { 0.125 } else { 0.25 }
                );
                assert_eq!(graph["84"]["inputs"]["pixels"], json!(["83", 0]));
                for node in ["77", "78", "79", "80", "81", "75:80", "75:122"] {
                    assert_eq!(graph[node], base[node]);
                }
                for (id, branch) in [("85", "positive"), ("86", "negative")] {
                    assert_eq!(
                        graph[id]["inputs"]["conditioning"],
                        base["75:63"]["inputs"][branch]
                    );
                    assert_eq!(graph[id]["inputs"]["latent"], json!(["84", 0]));
                    assert_eq!(graph["75:63"]["inputs"][branch], json!([id, 0]));
                }
                for (field, bad) in [
                    ("/82/inputs/image", json!(content)),
                    ("/83/inputs/megapixels", json!(1)),
                    ("/83/inputs/image", json!(["76", 0])),
                    ("/85/inputs/latent", json!(["75:122", 0])),
                    ("/75:63/inputs/negative", json!(["75:121", 0])),
                ] {
                    let mut altered = graph.clone();
                    *altered.pointer_mut(field).unwrap() = bad;
                    assert!(!matches_reference(&altered, &styled), "{field}");
                }
            }
        }
    }

    #[test]
    fn manifest_pins_distilled_graph() {
        let manifest: Value = serde_json::from_str(TEXT.manifest).unwrap();
        assert_eq!(manifest["sha256"], graph_hash());
        let graph: Value = serde_json::from_str(TEXT.api).unwrap();
        assert_eq!(
            graph["77:70"]["inputs"]["unet_name"],
            "flux-2-klein-4b.safetensors"
        );
        assert_eq!(graph["77:62"]["inputs"]["steps"], 4);
        assert_eq!(graph["77:63"]["inputs"]["cfg"], 1);
        assert_eq!(graph["77:66"]["inputs"]["batch_size"], 1);
        assert_eq!(graph[TEXT.output]["class_type"], "SaveImage");
        assert!(check_nodes(&json!({}), "0.49.0").is_err());
    }

    #[test]
    fn preflight_requires_upload_support_and_reference_latent_even_before_upload() {
        // A minimal object_info response. LoadImage lists no files and the
        // server marks ReferenceLatent.latent as optional.
        let node = |inputs: Value, output: &str| json!({"input": {"required": inputs}, "output": [output]});
        let mut info = json!({
            "LoadImage": node(json!({"image": [[], {"image_upload": true}]}), "IMAGE"),
            "ImageScaleToTotalPixels": node(json!({
                "image":["IMAGE"], "upscale_method":[["nearest-exact"]],
                "megapixels":["FLOAT"], "resolution_steps":["INT"]
            }), "IMAGE"),
            "VAEEncode": node(json!({"pixels":["IMAGE"], "vae":["VAE"]}), "LATENT"),
            "ReferenceLatent": {
                "input":{"required":{"conditioning":["CONDITIONING"]}, "optional":{"latent":["LATENT"]}},
                "output":["CONDITIONING"]
            },
            "UNETLoader": node(json!({"unet_name":[["flux-2-klein-4b.safetensors"]], "weight_dtype":[["default"]]}), "MODEL"),
            "CLIPLoader": node(json!({"clip_name":[["qwen_3_4b.safetensors"]], "type":[["flux2"]], "device":[["default"]]}), "CLIP"),
            "VAELoader": node(json!({"vae_name":[["flux2-vae.safetensors"]]}), "VAE"),
            "CLIPTextEncode": node(json!({"text":["STRING"], "clip":["CLIP"]}), "CONDITIONING"),
            "ConditioningZeroOut": node(json!({"conditioning":["CONDITIONING"]}), "CONDITIONING"),
            "CFGGuider": node(json!({"cfg":["FLOAT"], "model":["MODEL"], "positive":["CONDITIONING"], "negative":["CONDITIONING"]}), "GUIDER"),
            "EmptyFlux2LatentImage": node(json!({"width":["INT"], "height":["INT"], "batch_size":["INT"]}), "LATENT"),
            "Flux2Scheduler": node(json!({"width":["INT"], "height":["INT"], "steps":["INT"]}), "SIGMAS"),
            "RandomNoise": node(json!({"noise_seed":["INT"]}), "NOISE"),
            "KSamplerSelect": node(json!({"sampler_name":["COMBO", {"options":["euler"]}]}), "SAMPLER"),
            "SamplerCustomAdvanced": node(json!({
                "sampler":["SAMPLER"], "sigmas":["SIGMAS"], "noise":["NOISE"],
                "latent_image":["LATENT"], "guider":["GUIDER"]
            }), "LATENT"),
            "VAEDecode": node(json!({"samples":["LATENT"], "vae":["VAE"]}), "IMAGE"),
            "SaveImage": {"input":{"required":{"images":["IMAGE"], "filename_prefix":["STRING"]}}, "output_node":true}
        });
        check_edit_nodes(&info, "0.49.0").unwrap();
        check_low_memory_edit_nodes(&info, "0.49.0").unwrap();
        let mut restricted = info.clone();
        restricted["ImageScaleToTotalPixels"]["input"]["required"]["megapixels"] =
            json!(["FLOAT", {"min": 1.0, "max": 16.0}]);
        check_edit_nodes(&restricted, "0.49.0").unwrap();
        assert!(check_low_memory_edit_nodes(&restricted, "0.49.0").is_err());
        restricted["ImageScaleToTotalPixels"]["input"]["required"]["megapixels"] =
            json!(["FLOAT", {"min": 0.01, "max": 0.5}]);
        check_low_memory_edit_nodes(&restricted, "0.49.0").unwrap();
        assert!(check_edit_nodes(&restricted, "0.49.0").is_err());
        assert!(
            check_job_nodes(&rear(), &info, "0.49.0")
                .unwrap_err()
                .to_string()
                .contains("ImageFlip")
        );
        info["ImageFlip"] = node(
            json!({
                "image":["IMAGE", {}],
                "flip_method":["COMBO", {"options":["x-axis: vertically", "y-axis: horizontally"]}]
            }),
            "IMAGE",
        );
        check_job_nodes(&rear(), &info, "0.49.0").unwrap();
        for (path, bad) in [
            ("/output/0", json!("MASK")),
            ("/input/required/image/0", json!("MASK")),
            ("/input/required/flip_method", json!(["STRING"])),
            (
                "/input/required/flip_method/1/options",
                json!(["x-axis: vertically"]),
            ),
        ] {
            let mut invalid = info.clone();
            *invalid["ImageFlip"].pointer_mut(path).unwrap() = bad;
            assert!(check_job_nodes(&rear(), &invalid, "0.49.0").is_err());
            check_job_nodes(&job(), &invalid, "0.49.0").unwrap();
        }
        info.as_object_mut().unwrap().remove("ImageFlip");
        // Older ordinary edit jobs do not require ImageCrop, even when the
        // server advertises an incompatible version of this optional node.
        check_job_nodes(&job(), &info, "0.49.0").unwrap();
        assert!(check_job_nodes(&portrait(), &info, "0.49.0").is_err());
        assert!(check_job_nodes(&identity_job(), &info, "0.49.0").is_err());
        info["ImageCrop"] = node(
            json!({
                "image":["IMAGE"], "x":["INT", {"min":0,"max":16384}], "y":["INT"],
                "width":["INT"], "height":["INT"]
            }),
            "IMAGE",
        );
        check_job_nodes(&portrait(), &info, "0.49.0").unwrap();
        check_job_nodes(&identity_job(), &info, "0.49.0").unwrap();
        let with_style = Job {
            project_style: true,
            style_reference_id: Some(Uuid::new_v4().to_string()),
            ..job()
        };
        check_job_nodes(&with_style, &info, "0.49.0").unwrap();
        let two_styles = Job {
            secondary_style_reference_id: Some(Uuid::new_v4().to_string()),
            ..with_style.clone()
        };
        check_job_nodes(&two_styles, &info, "0.49.0").unwrap();
        let mut constrained = info.clone();
        constrained["ImageScaleToTotalPixels"]["input"]["required"]["megapixels"] =
            json!(["FLOAT",{"min":0.2,"max":16.0}]);
        check_job_nodes(&with_style, &constrained, "0.49.0").unwrap();
        assert!(check_job_nodes(&two_styles, &constrained, "0.49.0").is_err());
        let pair_only = Job {
            reference_id: None,
            ..two_styles
        };
        check_job_nodes(&pair_only, &constrained, "0.49.0").unwrap();
        let mut full_only = info.clone();
        full_only["ImageScaleToTotalPixels"]["input"]["required"]["megapixels"] =
            json!(["FLOAT", {"min":0.5,"max":16.0}]);
        check_edit_nodes(&full_only, "0.49.0").unwrap();
        assert!(check_job_nodes(&with_style, &full_only, "0.49.0").is_err());
        assert!(check_job_nodes(&identity_job(), &full_only, "0.49.0").is_err());
        for (path, bad) in [
            ("/output/0", json!("MASK")),
            ("/input/required/height/0", json!("FLOAT")),
            ("/input/required/x/1/max", json!(116)),
            ("/input/required/image/0", json!("MASK")),
        ] {
            let mut invalid = info.clone();
            *invalid["ImageCrop"].pointer_mut(path).unwrap() = bad;
            assert!(check_job_nodes(&portrait(), &invalid, "0.49.0").is_err());
            check_job_nodes(&job(), &invalid, "0.49.0").unwrap();
        }
        let upload = &mut info["LoadImage"]["input"]["required"]["image"][1]["image_upload"];
        *upload = json!(false);
        assert!(check_edit_nodes(&info, "0.49.0").is_err());
        info["LoadImage"]["input"]["required"]["image"][1]["image_upload"] = json!(true);
        info["ReferenceLatent"]["input"]["optional"]["latent"] = Value::Null;
        assert!(check_edit_nodes(&info, "0.49.0").is_err());
    }

    #[test]
    fn edit_conditions_both_branches_on_the_uploaded_reference() {
        let manifest: Value = serde_json::from_str(EDIT.manifest).unwrap();
        assert_eq!(manifest["sha256"], edit_graph_hash());
        assert_ne!(edit_graph_hash(), graph_hash());
        let job = job();
        assert_eq!(graph_hash_for_job(&job), edit_graph_hash());
        let path = format!("gameart/{}.png", job.reference_id.as_ref().unwrap());
        let graph = build(&job, Some(&path)).unwrap();
        assert_eq!(manifest["output"], output(&job));
        assert_eq!(
            graph[output(&job)]["inputs"]["filename_prefix"],
            prefix(&job)
        );
        assert_eq!(
            graph["75:70"]["inputs"]["unet_name"],
            "flux-2-klein-4b.safetensors"
        );
        assert_eq!(graph["75:62"]["inputs"]["steps"], 4);
        assert_eq!(graph["75:63"]["inputs"]["cfg"], 1);
        assert_eq!(graph["75:66"]["inputs"]["batch_size"], 1);
        assert_eq!(graph["75:74"]["inputs"]["text"], job.prompt);
        assert_eq!(graph["75:73"]["inputs"]["noise_seed"], u64::MAX);
        for id in ["75:62", "75:66"] {
            assert_eq!(graph[id]["inputs"]["width"], job.width);
            assert_eq!(graph[id]["inputs"]["height"], job.height);
        }
        assert_eq!(graph["76"]["inputs"]["image"], path);
        assert_eq!(graph["75:80"]["inputs"]["image"], json!(["76", 0]));
        assert_eq!(graph["75:122"]["inputs"]["pixels"], json!(["75:80", 0]));
        for branch in ["positive", "negative"] {
            let id = graph["75:63"]["inputs"][branch][0].as_str().unwrap();
            assert_eq!(graph[id]["class_type"], "ReferenceLatent");
            assert_eq!(graph[id]["inputs"]["latent"], json!(["75:122", 0]));
        }
    }

    #[test]
    fn low_memory_changes_only_the_edit_scale_and_uses_a_separate_hash() {
        let manifest: Value = serde_json::from_str(EDIT_LOW_MEMORY.manifest).unwrap();
        assert_eq!(manifest["sha256"], low_memory_edit_graph_hash());
        assert_eq!(manifest["profile"], "edit_low_memory_v1");
        assert_eq!(
            edit_graph_hash(),
            "7a90fe08029a83c05666fe9e96feafff5037bb8bf5ca6056a86578080993ce26"
        );
        assert_ne!(edit_graph_hash(), low_memory_edit_graph_hash());
        let mut normal = template(&EDIT, None);
        normal["75:80"]["inputs"]["megapixels"] = json!(0.5);
        assert_eq!(normal, template(&EDIT_LOW_MEMORY, None));
        for mut ordinary in [job(), portrait(), rear()] {
            let path = format!("gameart/{}.png", ordinary.reference_id.as_ref().unwrap());
            if ordinary.portrait_crop.is_some() {
                (ordinary.width, ordinary.height) = (768, 768);
                ordinary.face_mask = Some(gameart_studio::FaceMask {
                    cx: 500,
                    cy: 425,
                    rx: 175,
                    ry: 150,
                });
            } else {
                (ordinary.width, ordinary.height) = (624, 912);
                if ordinary.mirror_rear {
                    ordinary.rear_patches.push(gameart_studio::RearPatch {
                        x: 770,
                        y: 400,
                        w: 200,
                        h: 600,
                    });
                    validate_transform(&ordinary, 832, 1216).unwrap();
                }
            }
            let low = Job {
                low_memory: true,
                ..ordinary.clone()
            };
            let standard_graph = build(&ordinary, Some(&path)).unwrap();
            let mut reduced = build(&low, Some(&path)).unwrap();
            assert_eq!(reduced["75:80"]["inputs"]["megapixels"], 0.5);
            assert_ne!(graph_hash_for_job(&low), graph_hash_for_job(&ordinary));
            if Transform::for_job(&low).is_none() {
                assert_eq!(graph_hash_for_job(&low), low_memory_edit_graph_hash());
            }
            assert!(matches_reference(&reduced, &low));
            assert!(!matches_reference(&standard_graph, &low));
            assert!(!matches_reference(&reduced, &ordinary));
            reduced["75:66"]["inputs"]["height"] = json!(1024);
            assert!(!matches_reference(&reduced, &low));
        }
        let mut text = job();
        text.reference_id = None;
        let before = build(&text, None).unwrap();
        text.low_memory = true;
        assert_eq!(graph_hash_for_job(&text), graph_hash());
        assert_eq!(before, build(&text, None).unwrap());
    }

    #[test]
    fn portrait_crop_is_versioned_and_cannot_be_bypassed_in_history() {
        let mut job = portrait();
        let path = format!("gameart/{}.png", job.reference_id.as_ref().unwrap());
        let mut graph = build(&job, Some(&path)).unwrap();
        let digest = graph_hash_for_job(&job);
        assert_eq!(
            digest,
            "8ca23fa8404ad46fa9277ad68c471517960741ddf198659b32917a9c89baf479"
        );
        assert_ne!(digest, edit_graph_hash());
        assert_eq!(
            graph["77"],
            json!({
                "class_type":"ImageCrop",
                "inputs":{"image":["76",0],"x":117,"y":39,"width":287,"height":287}
            })
        );
        assert_eq!(graph["75:80"]["inputs"]["image"], json!(["77", 0]));
        graph["75:80"]["inputs"]["megapixels"] = json!(1.0);
        assert!(matches_reference(&graph, &job));
        for (key, wrong) in [
            ("/77/class_type", json!("ImageCropV2")),
            ("/77/inputs/x", json!(118)),
            ("/77/inputs/y", json!(38)),
            ("/77/inputs/width", json!(286)),
            ("/77/inputs/height", json!(288)),
            ("/77/inputs/image", json!(["76", 1])),
            ("/75:80/inputs/image", json!(["76", 0])),
            ("/75:122/inputs/pixels", json!(["76", 0])),
            ("/75:121/inputs/latent", json!(["75:66", 0])),
            ("/75:123/inputs/latent", json!(["75:66", 0])),
        ] {
            let mut wrong_graph = graph.clone();
            *wrong_graph.pointer_mut(key).unwrap() = wrong;
            assert!(!matches_reference(&wrong_graph, &job), "{key}");
        }
        job.portrait_crop.as_mut().unwrap().x += 1;
        assert_ne!(graph_hash_for_job(&job), digest);
        assert!(!matches_reference(&graph, &job));
        job.portrait_crop = None;
        assert!(!matches_reference(&graph, &job));
        let ordinary = build(&job, Some(&path)).unwrap();
        assert!(ordinary.get("77").is_none());
        job.portrait_crop = portrait().portrait_crop;
        assert!(!matches_reference(&ordinary, &job));
    }

    #[test]
    fn face_mask_hash_binds_the_ellipse_and_requires_a_square_portrait_crop() {
        let mut job = portrait();
        job.width = 1024;
        job.height = 1024;
        let unmasked = graph_hash_for_job(&job);
        job.face_mask = Some(gameart_studio::FaceMask {
            cx: 500,
            cy: 425,
            rx: 175,
            ry: 150,
        });
        validate_transform(&job, 404, 326).unwrap();
        let masked = graph_hash_for_job(&job);
        assert_ne!(masked, unmasked);
        job.face_mask.as_mut().unwrap().ry += 1;
        assert_ne!(masked, graph_hash_for_job(&job));
        job.width = 832;
        assert!(validate_transform(&job, 404, 326).is_err());
        job.width = 1024;
        job.face_mask.as_mut().unwrap().cx = 0;
        assert!(validate_transform(&job, 404, 326).is_err());
        job.face_mask.as_mut().unwrap().cx = 500;
        job.portrait_crop = None;
        assert!(validate_transform(&job, 404, 326).is_err());
    }

    #[test]
    fn portrait_requires_a_character_reference_and_a_square_fully_inside_it() {
        let mut job = portrait();
        let path = format!("gameart/{}.png", job.reference_id.as_ref().unwrap());
        validate_transform(&job, 404, 326).unwrap();
        assert!(validate_transform(&job, 403, 326).is_err());
        assert!(validate_transform(&job, 404, 325).is_err());
        job.kind = "background".into();
        assert!(build(&job, Some(&path)).is_err());
        job.kind = "character".into();
        job.portrait_crop.as_mut().unwrap().y = u32::MAX;
        assert!(build(&job, Some(&path)).is_err());
        job.portrait_crop = portrait().portrait_crop;
        job.reference_id = None;
        assert!(build(&job, None).is_err());
    }

    #[test]
    fn rear_patches_require_a_mirrored_reference_near_the_output_aspect() {
        let mut job = rear();
        let path = format!("gameart/{}.png", job.reference_id.as_ref().unwrap());
        let plain = graph_hash_for_job(&job);
        let patch = gameart_studio::RearPatch {
            x: 770,
            y: 400,
            w: 200,
            h: 600,
        };
        job.rear_patches.push(patch);
        assert_ne!(plain, graph_hash_for_job(&job));
        build(&job, Some(&path)).unwrap();
        validate_transform(&job, 832, 1216).unwrap();
        validate_transform(&job, 812, 1216).unwrap();
        assert!(validate_transform(&job, 800, 1216).is_err());
        job.mirror_rear = false;
        assert!(build(&job, Some(&path)).is_err());
        job.mirror_rear = true;
        job.rear_patches[0].x = u32::MAX;
        assert!(build(&job, Some(&path)).is_err());
        job.rear_patches = vec![patch; gameart_studio::MAX_REAR_PATCHES + 1];
        assert!(build(&job, Some(&path)).is_err());
    }

    #[test]
    fn rear_mirrors_only_the_reference_and_rejects_altered_history() {
        let mut job = rear();
        let path = format!("gameart/{}.png", job.reference_id.as_ref().unwrap());
        let graph = build(&job, Some(&path)).unwrap();
        assert_eq!(
            graph_hash_for_job(&job),
            "6dc93d51937aaccc074521222b67dd1eae4cf6b72f26c912af81ae5e1f451434"
        );
        assert_eq!(
            graph["77"],
            json!({
                "class_type":"ImageFlip",
                "inputs":{"image":["76",0],"flip_method":"y-axis: horizontally"}
            })
        );
        assert_eq!(graph["75:80"]["inputs"]["image"], json!(["77", 0]));
        assert_eq!(graph["75:122"]["inputs"]["pixels"], json!(["75:80", 0]));
        assert_eq!(graph["9"]["inputs"]["images"], json!(["75:65", 0]));
        assert_eq!(graph["75:65"]["class_type"], "VAEDecode");
        assert!(matches_reference(&graph, &job));
        for (key, wrong) in [
            ("/77/class_type", json!("ImageCrop")),
            ("/77/inputs/flip_method", json!("x-axis: vertically")),
            ("/77/inputs/image", json!(["75:65", 0])),
            ("/75:80/inputs/image", json!(["76", 0])),
            ("/9/inputs/images", json!(["77", 0])),
        ] {
            let mut wrong_graph = graph.clone();
            *wrong_graph.pointer_mut(key).unwrap() = wrong;
            assert!(!matches_reference(&wrong_graph, &job), "{key}");
        }
        job.mirror_rear = false;
        let ordinary = build(&job, Some(&path)).unwrap();
        assert_eq!(graph_hash_for_job(&job), edit_graph_hash());
        assert!(ordinary.get("77").is_none());
        assert!(!matches_reference(&graph, &job));
        job.mirror_rear = true;
        assert!(!matches_reference(&ordinary, &job));
        job.portrait_crop = portrait().portrait_crop;
        assert!(build(&job, Some(&path)).is_err());
        assert!(!matches_reference(&graph, &job));
        job.portrait_crop = None;
        job.view = portrait().view;
        assert!(build(&job, Some(&path)).is_err());
        job.view = rear().view;
        job.kind = "background".into();
        assert!(build(&job, Some(&path)).is_err());
        job.kind = "character".into();
        job.reference_id = None;
        assert!(build(&job, None).is_err());
    }

    #[test]
    fn never_falls_back_or_substitutes_another_upload() {
        let mut job = job();
        let path = format!("gameart/{}.png", job.reference_id.as_ref().unwrap());
        let graph = build(&job, Some(&path)).unwrap();
        assert!(build(&job, None).is_err());
        assert!(build(&job, Some("../art.png")).is_err());
        job.reference_id = Some(Uuid::new_v4().to_string());
        assert!(!matches_reference(&graph, &job));
        assert!(build(&job, Some(&path)).is_err());
        job.reference_id = None;
        assert!(build(&job, Some(&path)).is_err());
        let text = build(&job, None).unwrap();
        assert_eq!(graph_hash_for_job(&job), graph_hash());
        assert_eq!(output(&job), TEXT.output);
        assert_eq!(text["76"]["inputs"]["value"], job.prompt);
        assert!(matches_reference(&text, &job));
    }
}
