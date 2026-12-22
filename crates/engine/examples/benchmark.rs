//! Explicit opt-in, separate from cargo test. Uses the pinned local engine.
#[path = "support/server_args.rs"]
mod server_args;
use anyhow::{Context, Result, ensure};
use gameart_engine::Engine;
use gameart_studio::Batch;
use serde_json::json;
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let target = server_args::parse(&mut args)?;
    let path = PathBuf::from(args.next().context("시험용 절대 폴더를 지정하세요.")?);
    ensure!(args.next().is_none(), "시험 폴더는 한 곳만 지정하세요.");
    let engine = Engine::open(&path)?;
    let start = Instant::now();
    let report = engine.diagnose(target)?;
    ensure!(report.ready, "로컬 ComfyUI 및 모델을 확인하세요.");
    println!("diagnosis_ms={}", start.elapsed().as_millis());
    let db = &engine.studio;
    let project = db.create_project(serde_json::from_value(json!({
        "name":"1024px 생성 성능 시험","genre":"어드벤처","aspect":"1:1",
        "style":{"palette":"청록","line":"잉크","detail":"중","lighting":"석양","exclusions":"글자"}
    }))?)?;
    let pid = &project.id;
    let batch: Batch = serde_json::from_value(json!({
        "batchId":Uuid::new_v4().to_string(),"version":1,"kind":"character","mode":"real",
        "views":[""],"seeds":(706120..=706130).map(|n|n.to_string()).collect::<Vec<_>>(),
        "excluded":[],"width":1024,"height":1024,
        "prompt":"A hand-painted square portrait of a young adult lighthouse keeper with short silver hair and a moss green coat, holding a small amber lantern. Calm turquoise sea at sunset. Fine ink contours and textured gouache, quiet expression, original game character, no lettering."
    }))?;
    engine.enqueue(pid, batch)?;
    let begin = Instant::now();
    for n in 0..=10 {
        let before = begin.elapsed().as_millis();
        let deadline = Instant::now() + Duration::from_secs(60);
        while !engine.tick(pid)? {
            ensure!(
                Instant::now() < deadline,
                "GPU가 사용 중이거나 대기열이 중지되었습니다."
            );
            thread::sleep(Duration::from_millis(200));
        }
        let jobs = db.snapshot(pid)?.jobs;
        let job = &jobs[n];
        let out = job.output.as_ref().context("정상 출력 없음")?;
        ensure!(
            job.state == "succeeded" && out.width == 1024 && out.height == 1024,
            "출력 검증 실패"
        );
        println!(
            "run={n} start_ms={before} elapsed_ms={} seed={} hash={} timings_ms={}",
            out.elapsed_ms,
            job.seed,
            out.sha256,
            serde_json::to_string(&job.timings)?
        );
    }
    Ok(())
}
