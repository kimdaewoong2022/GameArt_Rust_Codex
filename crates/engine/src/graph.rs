use crate::weights::hash;
use anyhow::{Context, Result, ensure};
use gameart_studio::Job;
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

pub(crate) fn check_nodes(info: &Value, version: &str) -> Result<()> {
    check(&TEXT, info, version)
}

pub(crate) fn check_edit_nodes(info: &Value, version: &str) -> Result<()> {
    check(&EDIT, info, version)
}

fn check(workflow: &Workflow, info: &Value, version: &str) -> Result<()> {
    let api: Value = serde_json::from_str(workflow.api)?;
    let spec: Value = serde_json::from_str(workflow.manifest)?;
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
    job.reference_id.as_ref().is_none_or(|id| {
        Uuid::try_parse(id).is_ok_and(|v| v.to_string() == *id)
            && api["76"]["class_type"] == "LoadImage"
            && api["76"]["inputs"]["image"] == format!("gameart/{id}.png")
    })
}

pub(crate) fn build(job: &Job, uploaded: Option<&str>) -> Result<Value> {
    ensure!(
        job.reference_id.is_some() == uploaded.is_some(),
        "참조 이미지와 작업 유형이 일치하지 않습니다."
    );
    let template = workflow(job);
    let mut graph: Value = serde_json::from_str(template.api)?;
    let manifest: Value = serde_json::from_str(template.manifest)?;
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
        assert_eq!(output(&job), TEXT.output);
        assert_eq!(text["76"]["inputs"]["value"], job.prompt);
        assert!(matches_reference(&text, &job));
    }
}
