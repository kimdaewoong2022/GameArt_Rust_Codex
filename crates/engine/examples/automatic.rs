//! Isolated automatic character run. Supply authorized front-view PNGs.

use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, import_reference};

use serde_json::json;
use std::{fs, path::PathBuf};
use uuid::Uuid;

fn main() -> Result<()> {
    let paths = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    ensure!(!paths.is_empty(), "provide authorized front PNGs");
    let root = std::env::current_dir()?
        .join(".local/automatic")
        .join(Uuid::new_v4().to_string());
    fs::create_dir_all(&root)?;
    println!("{}", root.display());
    let engine = Engine::open(&root)?;
    let status = engine.diagnose(engine.settings())?;
    ensure!(status.edit_ready && status.ready);
    let db = &engine.studio;
    for path in paths {
        let pid=db.create_project(serde_json::from_value(json!({"name":format!("QA {}",Uuid::new_v4()),"genre":"adventure","aspect":"16:9","style":{"palette":"natural","line":"ink","detail":"paper","lighting":"soft","exclusions":"logos"}}))?)?.id;
        ensure!(fs::metadata(&path)?.len() <= 16 * 1024 * 1024);
        let source = import_reference(
            db,
            &pid,
            "front.png",
            &STANDARD.encode(fs::read(path)?),
            true,
        )?;
        println!("PROJECT {pid}");
        engine.enqueue_character_set(&pid, &source.id, 1, 8302)?;
        let mut last_progress = std::time::Instant::now();
        loop {
            if engine.tick(&pid)? {
                last_progress = std::time::Instant::now();
                continue;
            }
            let snapshot = db.snapshot(&pid)?;
            ensure!(!snapshot.paused, "queue paused in {pid}");
            if !snapshot.jobs.iter().any(|job| job.state == "queued")
                && db.pending_check(&pid)?.is_none()
            {
                break;
            }
            ensure!(
                last_progress.elapsed().as_secs() < 90,
                "GPU or worker unavailable in {pid}"
            );
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        let jobs = db.snapshot(&pid)?.jobs;
        ensure!(jobs.len() >= 6);
        for j in jobs {
            println!("{} {} {} {:?} {}", j.id, j.seed, j.state, j.quality, j.view);
            ensure!(
                j.state == "succeeded" && !matches!(j.quality.as_deref(), None | Some("검사 대기"))
            );
        }
    }
    Ok(())
}
