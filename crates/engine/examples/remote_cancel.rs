//! Opt-in smoke test. Run only against a dedicated local ComfyUI.
#[path = "support/server_args.rs"]
mod server_args;
use anyhow::{Context, Result, ensure};
use gameart_engine::{Engine, Settings};
use serde_json::json;
use std::{
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    ensure!(
        args.next().as_deref() == Some("--dedicated-local"),
        "전용 로컬 서버를 사용할 때만 --dedicated-local 옵션을 지정하세요."
    );
    let target = server_args::parse(&mut args)?;
    ensure!(args.next().is_none(), "예상하지 못한 인수입니다.");
    let dir = tempfile::tempdir()?;
    let engine = Engine::open(dir.path())?;
    let report = engine.diagnose(Settings {
        dedicated_comfy: true,
        ..target
    })?;
    ensure!(report.ready, "로컬 전용 ComfyUI와 모델을 확인하세요.");
    let db = &engine.studio;
    let pid=db.create_project(serde_json::from_value(json!({
        "name":"실행 중 취소 시험","genre":"어드벤처","aspect":"1:1",
        "style":{"palette":"청록","line":"잉크","detail":"중","lighting":"석양","exclusions":"글자"}
    }))?)?.id;
    engine.enqueue(&pid,serde_json::from_value(json!({
        "batchId":Uuid::new_v4().to_string(),"version":1,"kind":"background","mode":"real",
        "views":[""],"seeds":["706199"],"excluded":[],"width":1024,"height":1024,
        "prompt":"Quiet painted coastal village, a white lighthouse and an orchard, twilight, original background for a game."
    }))?)?;
    let jid = db.snapshot(&pid)?.jobs[0].id.clone();
    let elapsed = thread::scope(|scope| -> Result<_> {
        let worker = scope.spawn(|| engine.tick(&pid));
        let mut requested = None;
        let mut last_sequence = 0;
        while !worker.is_finished() {
            let j = db.job(&pid, &jid)?;
            if last_sequence != j.sequence {
                last_sequence = j.sequence;
                println!(
                    "state={} progress={}",
                    j.state,
                    serde_json::to_string(&j.progress)?
                );
            }
            if requested.is_none()
                && j.state == "running"
                && j.progress.is_some_and(|p| p.stage == "sampling")
            {
                let start = Instant::now();
                db.pause_queue(&pid, true)?;
                ensure!(
                    db.snapshot(&pid)?.paused,
                    "일시정지 상태가 반영되지 않았습니다."
                );
                println!("pause_snapshot_ms={}", start.elapsed().as_millis());
                requested = Some(Instant::now());
                db.cancel_job(&pid, &jid)?;
            }
            thread::sleep(Duration::from_millis(25));
        }
        ensure!(worker.join().expect("worker")?, "대기열이 사용 중입니다.");
        Ok(requested
            .context("실행 중 취소를 요청하지 못했습니다.")?
            .elapsed())
    })?;
    let job = db.job(&pid, &jid)?;
    ensure!(
        job.state == "cancelled" && job.output.is_none(),
        "취소 확인 실패"
    );
    println!(
        "prompt_id={} state={} cancel_ms={} progress={} timings_ms={}",
        db.remote(&pid, &jid)?.context("서버 작업 번호 없음")?.0,
        job.state,
        elapsed.as_millis(),
        serde_json::to_string(&job.progress)?,
        serde_json::to_string(&job.timings)?
    );
    Ok(())
}
