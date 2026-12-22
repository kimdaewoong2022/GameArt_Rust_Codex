//! Real, isolated reference-edit regression. Run only on cleared test artwork.
//! Arguments: --server PORT --models DIR [--baseline] [--low] [--region] [--seed=N] <front.png> <x> <y> <size> [...]
#[path = "support/server_args.rs"]
mod server_args;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, graph_hash_for_job, identity, import_reference};
use gameart_studio::{Batch, PortraitCrop};
use serde_json::json;
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const WALK: &str = "Full body, dynamic walking pose, mid-stride.";
const RUN: &str = "Full body, running pose with natural balance.";
const KEEP: &str = "Keep the same character, proportions, hairstyle, outfit, equipment and art style as the reference.";
const OUTFIT: &str = "Change only the clothing in the reference image. They wear a cropped windbreaker with oversized sleeves and tapered cargo pants. Preserve the character's identity, proportions and all other design details.";

fn main() -> Result<()> {
    let mut inputs = std::env::args().skip(1);
    let target = server_args::parse(&mut inputs)?;
    let mut args: Vec<_> = inputs.collect();
    let baseline = args.iter().any(|s| s == "--baseline");
    let low = args.iter().any(|s| s == "--low");
    let region = args.iter().any(|s| s == "--region");
    let seed: u64 = args
        .iter()
        .find_map(|s| s.strip_prefix("--seed="))
        .unwrap_or("1120409352")
        .parse()?;
    args.retain(|s| {
        !matches!(s.as_str(), "--baseline" | "--low" | "--region") && !s.starts_with("--seed=")
    });
    ensure!(
        !args.is_empty() && args.len().is_multiple_of(4),
        "사용 권한이 있는 시험용 정면 전신 PNG와 얼굴의 x y 크기를 입력하세요."
    );
    let root = std::env::current_dir()?
        .join(".local/identity")
        .join(Uuid::new_v4().to_string());
    let engine = Engine::open(&root)?;
    println!("QA {}", root.display());
    let report = engine.diagnose(target)?;
    ensure!(
        if low {
            report.low_memory_edit_ready
        } else {
            report.edit_ready
        },
        "참조 편집 환경을 확인하세요. {:?}",
        report.checks
    );
    let (width, height) = if low { (624, 912) } else { (832, 1216) };
    let mut anchors = Vec::new();
    let mut rows = Vec::new();
    for (index, args) in args.as_chunks::<4>().0.iter().enumerate() {
        let file = Path::new(&args[0]);
        let face = PortraitCrop {
            x: args[1].parse()?,
            y: args[2].parse()?,
            size: args[3].parse()?,
        };
        let pid = engine
            .studio
            .create_project(serde_json::from_value(json!({
                "name":format!("QA · {}",index+1),"genre":"RPG","aspect":"13:19",
                "style":{"palette":"","line":"","detail":"","lighting":"","exclusions":""}
            }))?)?
            .id;
        let source = import_reference(
            &engine.studio,
            &pid,
            "front.png",
            &STANDARD.encode(fs::read(file)?),
            true,
        )?;
        let original = image::open(engine.studio.reference_path(&pid, &source.id)?)?.into_rgb8();
        ensure!(face.fits(source.width, source.height));
        anchors.push((pid, source, original, face));
    }
    for (index, (pid, source, original, face)) in anchors.iter().enumerate() {
        let pid = pid.as_str();
        let face = *face;
        let mut cases = vec![
            ("walk", WALK, KEEP),
            ("run", RUN, KEEP),
            ("outfit", "", OUTFIT),
        ];
        if baseline {
            cases.extend_from_within(..);
        }
        for (i, (name, view, prompt)) in cases.into_iter().enumerate() {
            let dual = i < 3;
            let mode = if name == "outfit" { "outfit" } else { "pose" };
            let mut body = json!({
                "batchId":Uuid::new_v4().to_string(),"mode":"real","version":1,
                "kind":"character","referenceId":source.id,"width":width,"height":height,
                "seeds":[seed.to_string()],"views":[view],"prompt":prompt,
                "excluded":[],"lowMemory":low
            });
            if dual {
                body["identity"] = json!({"mode":mode,"face":face,"anchorId":source.id});
                if region && mode == "outfit" {
                    body["identity"]["regions"] = json!([{"x":120,"y":165,"w":760,"h":820}]);
                }
            }
            let batch: Batch = serde_json::from_value(body)?;
            let preview = engine.studio.preview(pid, &batch)?;
            engine.enqueue(pid, batch)?;
            let id = engine
                .studio
                .snapshot(pid)?
                .jobs
                .last()
                .context("작업 없음")?
                .id
                .clone();
            let start = Instant::now();
            let j = loop {
                ensure!(
                    start.elapsed() < Duration::from_secs(240),
                    "대기열 확인 필요"
                );
                if !engine.tick(pid)? {
                    thread::sleep(Duration::from_millis(250));
                    continue;
                }
                let job = engine.studio.job(pid, &id)?;
                ensure!(job.state == "succeeded", "작업 상태 {}", job.state);
                if job.quality.as_deref() != Some("검사 대기") {
                    break job;
                }
            };
            let output = j.output.as_ref().context("결과 없음")?;
            ensure!(
                j.prompt == preview[0].prompt
                    && j.reference_id.as_ref() == Some(&source.id)
                    && j.identity.is_some() == dual
                    && graph_hash_for_job(&j) == output.graph_hash
            );
            let result = image::open(engine.studio.image_path(pid, &id)?)?.into_rgb8();
            let check = identity::compare(original, &result, face)?;
            if dual {
                ensure!(
                    j.identity_score == Some(check.score)
                        && j.identity_match == Some(check.located)
                );
            }
            let protected = identity::head_preserved(original, &result, face);
            let mut exterior = 0usize;
            if dual && region && mode == "outfit" {
                let (w, h) = result.dimensions();
                let scaled =
                    image::imageops::resize(original, w, h, image::imageops::FilterType::Lanczos3);
                let xs = w * 120 / 1000..(w * 880).div_ceil(1000);
                let ys = h * 165 / 1000..(h * 985).div_ceil(1000);
                for (x, y, pixel) in result.enumerate_pixels() {
                    if !xs.contains(&x) || !ys.contains(&y) {
                        ensure!(
                            pixel == scaled.get_pixel(x, y),
                            "의상 영역 밖 변경 ({x}, {y})"
                        );
                        exterior += 1;
                    }
                }
                println!("의상 영역 밖 {exterior}픽셀 일치");
            }
            let control = anchors
                .iter()
                .filter(|(other_id, ..)| other_id != pid)
                .map(|(other_id, _, other, crop)| {
                    identity::compare(other, &result, *crop)
                        .map(|c| json!({"project":other_id,"score":c.score,"issue":c.issue}))
                })
                .collect::<Result<Vec<_>>>()?;
            println!(
                "{} {name} dual={dual} {} {}ms score={} protected={protected} {:?} negative={control:?}",
                index + 1,
                id,
                output.elapsed_ms,
                check.score,
                j.quality
            );
            rows.push(
                json!({"case":index+1,"name":name,"dual":dual,"project":pid,"job":j,
                "reference":source,"face":face,"score":check.score,"matched":check.located,
                "issue":check.issue,"protected":protected,"verifiedExteriorPixels":exterior,"controls":control}),
            );
            fs::write(root.join("results.json"), serde_json::to_vec_pretty(&rows)?)?;
        }
    }
    Ok(())
}
