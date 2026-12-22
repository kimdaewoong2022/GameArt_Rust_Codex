//! Called by scripts/test-gpu-limit.py only. Uses an isolated, allocator-limited
//! server for the failure and the ordinary local runtime for the approved retry.
#[path = "support/server_args.rs"]
mod server_args;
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
    let mut args = std::env::args().skip(1);
    let normal = server_args::parse(&mut args)?;
    ensure!(
        args.next().as_deref() == Some("--limited-port"),
        "제한 서버의 --limited-port를 별도로 지정하세요."
    );
    let limited_port: u16 = args.next().context("제한 서버 포트 누락")?.parse()?;
    ensure!(
        limited_port != 0 && limited_port != normal.comfy_port && limited_port != normal.lm_port,
        "제한 서버 포트는 정상 서버 및 기획 서버와 달라야 합니다."
    );
    let root = PathBuf::from(args.next().context("isolated test folder required")?);
    ensure!(
        !root.as_os_str().is_empty() && !root.try_exists()? && args.next().is_none(),
        "새 시험 경로를 하나 지정하세요."
    );
    eprintln!(
        "할당량 제한 시험은 127.0.0.1:{limited_port}, 축소 재시도는 127.0.0.1:{}에서 실행합니다.",
        normal.comfy_port
    );
    let engine = Engine::open(&root)?;
    let mut limited = normal.clone();
    limited.comfy_port = limited_port;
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
    ensure!(
        engine.diagnose(normal)?.ready,
        "축소 재시도용 정상 서버 진단 실패"
    );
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
