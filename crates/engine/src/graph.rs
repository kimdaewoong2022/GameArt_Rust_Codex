use crate::weights::hash;
use anyhow::{Context, Result, ensure};
use gameart_studio::{Job, MAX_REFERENCE_AXIS, PortraitCrop, is_rear_view};
use serde_json::{Value, json};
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
const TRANSFORM: &str = "77";
const HORIZONTAL: &str = "y-axis: horizontally";

#[derive(Clone, Copy)]
enum Transform {
    Portrait(PortraitCrop),
    MirrorRear,
}

impl Transform {
    fn for_job(job: &Job) -> Option<Self> {
        job.portrait_crop
            .map(Self::Portrait)
            .or(job.mirror_rear.then_some(Self::MirrorRear))
    }

    fn class(self) -> &'static str {
        match self {
            Self::Portrait(_) => "ImageCrop",
            Self::MirrorRear => "ImageFlip",
        }
    }
}

// The reviewed edit workflow stays byte-for-byte unchanged on disk. Only
// transform the reference upstream of scaling, never the generated pixels.
fn template(workflow: &Workflow, transform: Option<Transform>) -> Value {
    let mut graph: Value = serde_json::from_str(workflow.api).expect("embedded workflow JSON");
    if let Some(transform) = transform {
        let inputs = match transform {
            Transform::Portrait(crop) => json!({
                "image": ["76", 0], "x": crop.x, "y": crop.y,
                "width": crop.size, "height": crop.size
            }),
            Transform::MirrorRear => json!({"image": ["76", 0], "flip_method": HORIZONTAL}),
        };
        graph[TRANSFORM] = json!({"class_type":transform.class(), "inputs":inputs});
        graph["75:80"]["inputs"]["image"] = json!([TRANSFORM, 0]);
    }
    graph
}

// ComfyUI clamps out-of-range coordinates and silently truncates rectangles.
// A square that would be clipped must never reach the server.
fn validate_options(job: &Job) -> Result<()> {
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
    job.face_mask.is_some() || !job.rear_patches.is_empty()
}

fn workflow(job: &Job) -> &'static Workflow {
    if job.reference_id.is_some() {
        &EDIT
    } else {
        &TEXT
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

/// The variant pins the transform parameters, wiring and local compositing. Keep keys in
/// canonical order even if a consumer enables serde_json's preserve_order.
pub fn graph_hash_for_job(job: &Job) -> String {
    if let Some(transform) = Transform::for_job(job) {
        let version = match transform {
            Transform::Portrait(_) => "portrait_v1",
            Transform::MirrorRear => "rear_mirror_v1",
        };
        let mut graph = template(&EDIT, Some(transform));
        graph.sort_all_objects();
        let mut recipe = format!("{version}\n{graph}");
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
        hash(recipe.as_bytes())
    } else {
        hash(workflow(job).api.as_bytes())
    }
}

pub(crate) fn check_nodes(info: &Value, version: &str) -> Result<()> {
    check(&TEXT, info, version, None)
}

pub(crate) fn check_edit_nodes(info: &Value, version: &str) -> Result<()> {
    check(&EDIT, info, version, None)
}

pub(crate) fn check_job_nodes(job: &Job, info: &Value, version: &str) -> Result<()> {
    validate_options(job)?;
    check(workflow(job), info, version, Transform::for_job(job))
}

fn check(
    workflow: &Workflow,
    info: &Value,
    version: &str,
    transform: Option<Transform>,
) -> Result<()> {
    let api = template(workflow, transform);
    let mut spec: Value = serde_json::from_str(workflow.manifest)?;
    if let Some(transform) = transform {
        let class = transform.class();
        ensure!(info[class].is_object(), "노드 {class} 누락");
        spec["nodes"][TRANSFORM] = json!(class);
    }
    ensure!(
        spec["sha256"] == hash(workflow.api.as_bytes())
            && spec["output"] == workflow.output
            && api[workflow.output]["class_type"] == "SaveImage",
        "그래프 해시 또는 출력 노드 불일치"
    );
    ensure!(
        spec["comfyVersion"] == version,
        "ComfyUI {version} · 호환 버전 {} 필요",
        spec["comfyVersion"]
    );
    for (id, node) in api.as_object().unwrap() {
        let class = node["class_type"].as_str().unwrap();
        ensure!(
            spec["nodes"][id] == class && info[class].is_object(),
            "노드 {class} 누락"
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
                    Some("FLOAT") => value.is_number(),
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
    let Some(id) = &job.reference_id else {
        return true;
    };
    if !Uuid::try_parse(id).is_ok_and(|v| v.to_string() == *id)
        || api["76"]["class_type"] != "LoadImage"
        || api["76"]["inputs"]["image"] != format!("gameart/{id}.png")
    {
        return false;
    }
    let Some(transform) = Transform::for_job(job) else {
        return api["75:80"]["inputs"]["image"] == json!(["76", 0]) && api.get(TRANSFORM).is_none();
    };
    // ComfyUI coerces FLOAT literals and may add runtime metadata. Compare
    // node classes, all links (including both conditioning branches), and
    // exact transform inputs when reconciling history or cancelling a prompt.
    let expected = template(&EDIT, Some(transform));
    api[TRANSFORM]["inputs"] == expected[TRANSFORM]["inputs"]
        && expected.as_object().unwrap().iter().all(|(id, node)| {
            api[id]["class_type"] == node["class_type"]
                && node["inputs"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .all(|(key, input)| !input.is_array() || api[id]["inputs"][key] == *input)
        })
}

pub(crate) fn build(job: &Job, uploaded: Option<&str>) -> Result<Value> {
    ensure!(
        job.reference_id.is_some() == uploaded.is_some(),
        "참조 이미지와 작업 유형이 일치하지 않습니다."
    );
    validate_options(job)?;
    let workflow = workflow(job);
    let mut graph = template(workflow, Transform::for_job(job));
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
    patch("width", json!(job.width))?;
    patch("height", json!(job.height))?;
    patch("prefix", json!(prefix(job)))?;
    if let Some(path) = uploaded {
        patch("reference", json!(path))?;
        patch("schedulerWidth", json!(job.width))?;
        patch("schedulerHeight", json!(job.height))?;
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
        info["ImageCrop"] = node(
            json!({
                "image":["IMAGE"], "x":["INT", {"min":0,"max":16384}], "y":["INT"],
                "width":["INT"], "height":["INT"]
            }),
            "IMAGE",
        );
        check_job_nodes(&portrait(), &info, "0.49.0").unwrap();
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
