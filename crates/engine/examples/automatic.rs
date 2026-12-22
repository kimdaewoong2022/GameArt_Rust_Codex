//! Isolated automatic character run. Supply authorized front-view PNGs.
//! Each completed project writes a compact report under the printed QA root.

#[path = "support/review.rs"]
pub mod review;
#[path = "support/server_args.rs"]
mod server_args;

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, import_reference};

use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};
use uuid::Uuid;

fn initial_seed() -> Result<u64> {
    match std::env::var("GAMEART_QA_SEED") {
        Ok(raw) => raw
            .parse()
            .context("GAMEART_QA_SEED must be an unsigned 64-bit integer"),
        Err(std::env::VarError::NotPresent) => Ok(8302),
        Err(e) => Err(e.into()),
    }
}

fn main() -> Result<()> {
    let seed = initial_seed()?;
    let mut args = std::env::args().skip(1);
    let target = server_args::parse(&mut args)?;
    let paths = args.map(PathBuf::from).collect::<Vec<_>>();
    ensure!(!paths.is_empty(), "provide authorized front PNGs");
    let root = std::env::current_dir()?
        .join(".local/automatic")
        .join(Uuid::new_v4().to_string());
    fs::create_dir_all(&root)?;
    println!("{}", root.display());
    let engine = Engine::open(&root)?;
    let status = engine.diagnose(target)?;
    ensure!(status.edit_ready && status.ready);
    let db = &engine.studio;
    let total = paths.len();
    let mut summaries = Vec::new();
    let mut passed_total = 0;
    let mut retry_total = 0;
    for (index, path) in paths.into_iter().enumerate() {
        let started = std::time::Instant::now();
        let pid=db.create_project(serde_json::from_value(json!({"name":format!("QA {}",Uuid::new_v4()),"genre":"adventure","aspect":"16:9","style":{"palette":"natural","line":"ink","detail":"paper","lighting":"soft","exclusions":"logos"}}))?)?.id;
        ensure!(fs::metadata(&path)?.len() <= 16 * 1024 * 1024);
        let bytes = fs::read(path)?;
        let reference_hash = format!("{:x}", Sha256::digest(&bytes));
        let source = import_reference(db, &pid, "front.png", &STANDARD.encode(bytes), true)?;
        println!("PROJECT {pid}");
        engine.enqueue_character_set(&pid, &source.id, 1, seed)?;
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
        let mut retry_seeds = std::collections::HashSet::new();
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
            if retry.is_some() {
                let next = selected.seed.parse::<u64>()?;
                ensure!(
                    next != seed && retry_seeds.insert(next),
                    "reused retry seed {next}"
                );
            }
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
                "originalSha256":first.output.as_ref().context("missing original")?.sha256,
                "final":selected.id,"seed":selected.seed,"quality":selected.quality,
                "sha256":output.sha256
            }));
        }
        ensure!(jobs.len() == 6 + retries, "orphaned retry in {pid}");
        let manual = 6 - passed;
        let summary = json!({
            "project":pid,"input":index+1,"referenceSha256":reference_hash,
            "storedReferenceSha256":source.sha256,
            "initialSeed":seed.to_string(),"passed":passed,"manual":manual,
            "retries":retries,"elapsedMs":started.elapsed().as_millis(),
        });
        let mut report = summary.clone();
        report["results"] = json!(results);
        fs::write(
            root.join(format!("{pid}.json")),
            serde_json::to_vec_pretty(&report)?,
        )?;
        println!("SUMMARY passed={passed} manual={manual} retries={retries}");
        summaries.push(summary);
        passed_total += passed;
        retry_total += retries;
        let completed = summaries.len();
        let run = json!({
            "requested":total,"completed":completed,"initialSeed":seed.to_string(),
            "passed":passed_total,"manual":completed*6-passed_total,
            "retries":retry_total,"projects":summaries,
        });
        // A reviewer can open the last complete summary during a long run.
        let mut next = tempfile::NamedTempFile::new_in(&root)?;
        serde_json::to_writer_pretty(&mut next, &run)?;
        next.persist(root.join("summary.json"))?;
    }
    review::write_page(&root)
}
