//! Called by scripts/test-gpu-limit.py only. Uses an isolated, allocator-limited
//! server for the failure and the ordinary local runtime for the approved retry.
use anyhow::{Context, Result, ensure};
use gameart_engine::Engine;
use serde_json::json;
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let root = PathBuf::from(args.next().context("isolated test folder required")?);
    let port: u16 = args
        .next()
        .context("limited port required")?
        .to_string_lossy()
        .parse()?;
    ensure!(
        port != 8188 && !root.exists(),
        "별도 시험 경로와 서버가 필요합니다."
    );
    let engine = Engine::open(&root)?;
    let normal = engine.settings();
    let mut limited = normal.clone();
    limited.comfy_port = port;
    ensure!(engine.diagnose(limited)?.ready, "제한 서버 진단 실패");
    let db = &engine.studio;
    let pid = db
        .create_project(serde_json::from_value(json!({
            "name":"GPU allocation QA","genre":"어드벤처","aspect":"1:1",
            "style":{"palette":"","line":"","detail":"","lighting":"","exclusions":""}
        }))?)?
        .id;
    engine.enqueue(
        &pid,
        serde_json::from_value(json!({
            "batchId":Uuid::new_v4().to_string(),"version":1,"mode":"real","kind":"character",
            "width":1024,"height":1024,"seeds":["706198"],"views":[""],"excluded":[],
            "prompt":"A small brass lantern on a lighthouse keeper's table, hand-painted gouache."
        }))?,
    )?;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        match engine.tick(&pid) {
            Ok(false) if Instant::now() < deadline => thread::sleep(Duration::from_millis(200)),
            Err(e) if e.to_string().contains("GPU_OOM") => break,
            result => anyhow::bail!("GPU_OOM expected, got {result:?}"),
        }
    }
    let failed = db.snapshot(&pid)?;
    let old = &failed.jobs[0];
    ensure!(failed.paused && old.state == "failed" && old.output.is_none());
    ensure!(engine.diagnose(normal)?.ready, "전용 8188 서버 진단 실패");
    ensure!(engine.reduced_job(&pid, &old.id, 1024, 1024).is_err());
    let new = engine.reduced_job(&pid, &old.id, 768, 768)?;
    ensure!(new.id != old.id && new.reduced_from.as_ref() == Some(&old.id) && new.seed == old.seed);
    ensure!(db.snapshot(&pid)?.paused && !engine.tick(&pid)?);
    db.pause_queue(&pid, false)?;
    ensure!(engine.tick(&pid)?);
    let after = db.snapshot(&pid)?;
    ensure!(
        after.jobs.len() == 2
            && after.jobs[0].state == "failed"
            && after.jobs[1].state == "succeeded"
    );
    let result = after.jobs[1].output.as_ref().context("새 출력 없음")?;
    ensure!(result.width == 768 && result.height == 768);
    println!(
        "GPU_OOM 1024x1024 paused -> 768x768 {}ms {}",
        result.elapsed_ms, result.sha256
    );
    Ok(())
}
