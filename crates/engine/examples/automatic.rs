//! Isolated automatic character run. Supply authorized front-view PNGs.
//! Each completed project writes a compact report under the printed QA root.

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, import_reference};

use serde_json::json;
use sha2::{Digest, Sha256};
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
        for j in &jobs {
            println!("{} {} {} {:?} {}", j.id, j.seed, j.state, j.quality, j.view);
            ensure!(
                j.state == "succeeded" && !matches!(j.quality.as_deref(), None | Some("검사 대기"))
            );
        }
        let originals: Vec<_> = jobs.iter().filter(|j| j.retry_of.is_none()).collect();
        let views = originals
            .iter()
            .map(|j| &j.view)
            .collect::<std::collections::HashSet<_>>();
        ensure!(
            originals.len() == 6 && views.len() == 6,
            "expected six distinct views in {pid}"
        );
        let mut results = Vec::new();
        let mut passed = 0;
        let mut retries = 0;
        for first in originals {
            let mut children = jobs
                .iter()
                .filter(|j| j.retry_of.as_ref() == Some(&first.id));
            let retry = children.next();
            ensure!(
                children.next().is_none(),
                "multiple retries of {}",
                first.id
            );
            ensure!(
                retry.is_some()
                    == first
                        .quality
                        .as_deref()
                        .is_some_and(|q| q.starts_with("재생성 등록")),
                "retry verdict mismatch for {}",
                first.id
            );
            let selected = retry.unwrap_or(first);
            ensure!(
                selected.view == first.view && selected.reference_id == first.reference_id,
                "retry changed view or reference"
            );
            retries += usize::from(retry.is_some());
            match selected.quality.as_deref() {
                Some("기초 검사 통과") => passed += 1,
                Some(q) if q.starts_with("수동 검수 필요") => (),
                _ => anyhow::bail!("missing final verdict for {}", selected.id),
            }
            let output = selected.output.as_ref().context("missing output")?;
            let png = fs::read(db.image_path(&pid, &selected.id)?)?;
            ensure!(
                format!("{:x}", Sha256::digest(&png)) == output.sha256,
                "PNG checksum mismatch for {}",
                selected.id
            );
            results.push(json!({
                "view":first.view,"original":first.id,"firstCheck":first.quality,
                "final":selected.id,"seed":selected.seed,"quality":selected.quality,
                "sha256":output.sha256
            }));
        }
        ensure!(jobs.len() == 6 + retries, "orphaned retry in {pid}");
        let manual = 6 - passed;
        let report = json!({"project":pid,"passed":passed,"manual":manual,"retries":retries,"results":results});
        fs::write(
            root.join(format!("{pid}.json")),
            serde_json::to_vec_pretty(&report)?,
        )?;
        println!("SUMMARY passed={passed} manual={manual} retries={retries}");
    }
    Ok(())
}
