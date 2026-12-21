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
