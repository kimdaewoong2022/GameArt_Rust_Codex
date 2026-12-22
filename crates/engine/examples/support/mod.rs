use anyhow::{Context, Result, ensure};
use gameart_engine::Engine;
use gameart_studio::Job;
use serde_json::{Value, json};
use std::{
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;
pub(super) fn generate(engine: &Engine, pid: &str, mut body: Value) -> Result<Vec<Job>> {
    body["batchId"] = json!(Uuid::new_v4().to_string());
    body["mode"] = json!("real");
    if body["version"].is_null() {
        body["version"] = json!(1);
    }
    if body["kind"].is_null() {
        body["kind"] = json!("character");
    }
    body["excluded"] = json!([]);
    // An identity chain shares the per-user GPU lock with every other
    // project. Its queued work may be waiting on several real images.
    let wait = Duration::from_secs(
        if body["identity"].is_object() || body["projectStyle"] == true {
            480
        } else {
            90
        },
    );
    let batch = serde_json::from_value(body)?;
    let preview = engine.studio.preview(pid, &batch)?;
    let offset = engine.studio.snapshot(pid)?.jobs.len();
    engine.enqueue(pid, batch)?;
    let mut outputs = Vec::new();
    for (index, combo) in preview.into_iter().enumerate() {
        let start = Instant::now();
        while !engine.tick(pid)? {
            ensure!(start.elapsed() < wait, "대기열 확인 필요");
            thread::sleep(Duration::from_millis(200));
        }
        let job = engine.studio.snapshot(pid)?.jobs[offset + index].clone();
        ensure!(
            job.state == "succeeded" && job.prompt == combo.prompt && job.seed == combo.seed,
            "생성 또는 미리보기 대조 실패 · {} · {} · {:?}",
            job.id,
            job.state,
            job.error
        );
        let output = job.output.as_ref().context("원본 없음")?;
        println!(
            "{} {} {}ms {} {}",
            job.id, job.seed, output.elapsed_ms, output.sha256, job.view
        );
        outputs.push(job);
    }
    Ok(outputs)
}
