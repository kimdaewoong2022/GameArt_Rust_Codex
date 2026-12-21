//! Opt-in reference test, isolated from the desktop. No delivery rights are granted.
use anyhow::{Context, Result, ensure};
use gameart_engine::Engine;
use gameart_studio::{Job, ReviewInput};
use serde_json::{Value, json};
use std::{
    fs, thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
const CHARACTER: &str = "A small full-body character in the center of a tall page of cream paper, occupying only 75 percent of the frame height. One original adult lighthouse keeper, standing, both boots and top of head fully visible with plenty of empty margin. A friendly face with freckles, short silver hair, moss green knee-length raincoat with a mustard hood, dark trousers, brown boots. One small brass lantern hangs from a belt at the keeper's own left hip. Front-facing, both arms relaxed. Expressive hand-painted gouache game character, simple clean ink outline, muted palette, amber dawn rim light.";
fn generate(engine: &Engine, pid: &str, mut body: Value) -> Result<Vec<Job>> {
    body["batchId"] = json!(Uuid::new_v4().to_string());
    body["mode"] = json!("real");
    body["version"] = json!(1);
    body["kind"] = json!("character");
    body["excluded"] = json!([]);
    let batch = serde_json::from_value(body)?;
    let preview = engine.studio.preview(pid, &batch)?;
    let offset = engine.studio.snapshot(pid)?.jobs.len();
    engine.enqueue(pid, batch)?;
    let mut outputs = Vec::new();
    for (index, combo) in preview.into_iter().enumerate() {
        let start = Instant::now();
        while !engine.tick(pid)? {
            ensure!(
                start.elapsed() < Duration::from_secs(90),
                "대기열 확인 필요"
            );
            thread::sleep(Duration::from_millis(200));
        }
        let job = engine.studio.snapshot(pid)?.jobs[offset + index].clone();
        ensure!(job.state == "succeeded" && job.prompt == combo.prompt && job.seed == combo.seed);
        let output = job.output.as_ref().context("원본 없음")?;
        println!(
            "{} {} {}ms {} {}",
            job.id, job.seed, output.elapsed_ms, output.sha256, job.view
        );
        outputs.push(job);
    }
    Ok(outputs)
}
// The fixture uses plain cream paper. This diagnostic measures silhouette
// framing only; garment and identity checks remain visual.
fn measure(path: &std::path::Path) -> Result<()> {
    let image = image::open(path)?.into_rgb8();
    let paper = image.get_pixel(0, 0);
    let mut rows = image.rows().enumerate().filter_map(|(y, row)| {
        let hits = row
            .filter(|pixel| {
                pixel
                    .0
                    .iter()
                    .zip(&paper.0)
                    .any(|(a, b)| a.abs_diff(*b) > 55)
            })
            .take(8)
            .count();
        (hits == 8).then_some(y)
    });
    let top = rows.next().context("배경과 구별되는 픽셀이 없습니다.")?;
    let bottom = rows.next_back().unwrap_or(top);
    println!(
        "{} top={top} bottom={bottom} height={}",
        path.file_stem().unwrap_or_default().to_string_lossy(),
        bottom - top + 1
    );
    Ok(())
}

fn main() -> Result<()> {
    let mode = std::env::args()
        .nth(1)
        .context("--verify, --rear-check, --legacy-input 또는 --measure를 지정하세요.")?;
    if mode == "--measure" {
        let images = std::env::args_os().skip(2).collect::<Vec<_>>();
        ensure!(!images.is_empty(), "시험용 PNG 경로를 지정하세요.");
        return images
            .iter()
            .try_for_each(|p| measure(std::path::Path::new(p)));
    }
    ensure!(matches!(
        mode.as_str(),
        "--verify" | "--legacy-input" | "--rear-check"
    ));
    let path = std::env::current_dir()?
        .join(".local/consistency")
        .join(Uuid::new_v4().to_string());
    fs::create_dir_all(&path)?;
    let engine = Engine::open(&path)?;
    let db = &engine.studio;
    let report = engine.diagnose(engine.settings())?;
    ensure!(report.ready && report.edit_ready, "생성 및 편집 진단 실패");
    let pid=db.create_project(serde_json::from_value(json!({
        "name":"QA · character continuity","genre":"어드벤처","aspect":"16:9",
        "style":{"palette":"green ochre","line":"ink","detail":"paper","lighting":"golden","exclusions":"logos"}
    }))?)?.id;
    println!(
        "originals {}",
        path.join("projects").join(&pid).join("originals").display()
    );
    let parent=generate(&engine,&pid,json!({"width":832,"height":1216,"views":[""],"seeds":["8102"],
            "prompt":CHARACTER,"locks":{"hair":"short silver hair","equipment":"brass lantern on the left hip","outfit":"moss green coat with mustard hood"}}))?.remove(0);
    db.review_asset(
        &pid,
        &parent.id,
        ReviewInput {
            status: "approved".into(),
            checklist: vec!["기준본".into()],
            actor: "QA fixture".into(),
            notes: "Local test only".into(),
        },
    )?;
    let source = db.derive_reference(&pid, &parent.id)?;
    if mode == "--rear-check" {
        generate(
            &engine,
            &pid,
            json!({"width":832,"height":1216,"seeds":["8302","8301","8303"],"referenceId":source.id,
           "prompt":"Keep the same lighthouse keeper, raised hood, coat, lantern clipped to the waist belt, boots and cream background.",
           "views":["Full-body rear view, facing away from the viewer."],"mirrorRear":true,
           "locks":{"headwear":"solid mustard yellow hood worn up over the entire head"}}),
        )?;
        return Ok(());
    }
    let mut views = json!({"width":832,"height":1216,"seeds":["8302"],"referenceId":source.id,
        "prompt":"Keep the same lighthouse keeper, raised hood, coat, lantern clipped to the waist belt, boots and cream background.",
        "views":["Full-body front view, facing the viewer.","Full-body profile showing the character's own left side.","Full-body rear view, facing away from the viewer."]});
    if mode == "--verify" {
        views["mirrorRear"] = json!(true);
    }
    let mut results = generate(&engine, &pid, views)?;
    let mut portraits = json!({"width":1024,"height":1024,"seeds":["8401"],"referenceId":source.id,
        "prompt":"Keep the same keeper, hairstyle, hood, outfit and illustrated style. Change only the expression.",
        "views":["Head and shoulders portrait with a gentle smile.","Head and shoulders portrait with a surprised expression.","Head and shoulders portrait with a serious frown."]});
    if mode == "--verify" {
        portraits["portraitCrop"] = json!({"x":256,"y":270,"size":320});
    }
    results.extend(generate(&engine, &pid, portraits)?);
    ensure!(
        results.len() == 6
            && results
                .iter()
                .all(|j| j.parent_job_id.as_ref() == Some(&parent.id)
                    && j.reference_id.as_ref() == Some(&source.id)
                    && j.locks == parent.locks)
    );
    println!(
        "Verified all six jobs against the immutable reference {}",
        source.sha256
    );
    Ok(())
}
