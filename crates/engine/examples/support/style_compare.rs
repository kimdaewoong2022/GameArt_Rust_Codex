//! Paired comparison on an existing style_check fixture, preserving its first 12 jobs.
use super::{PEOPLE, PLACES, sheet, support};
use anyhow::{Context, Result, ensure};
use gameart_engine::{Engine, graph_hash, graph_hash_for_job};
use gameart_studio::{Job, ProjectInput, ReviewInput, Snapshot};
use image::GenericImageView;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fmt::Write, fs, path::Path};

#[path = "style_palette.rs"]
pub(super) mod palette;

const ANCHOR: &str = "A still life study for a coastal adventure picture book. A deep navy enamel teapot and an ivory cup rest on a folded sea green linen cloth with a narrow coral stripe. Softly lit wooden tabletop against a simple pale plaster wall. A close view of just the objects and the quiet interplay of shadows. Full bleed square painting.";

pub(super) fn png(pid: &str, job: &Job) -> String {
    format!("projects/{pid}/originals/{}.png", job.id)
}

pub(super) fn check(root: &Path, pid: &str, job: &Job, seen: &mut HashSet<String>) -> Result<()> {
    let output = job.output.as_ref().context("생성 기록 누락")?;
    let data = fs::read(root.join(png(pid, job)))?;
    ensure!(job.mode == "real" && job.state == "succeeded" && job.project_style);
    ensure!(job.reference_id.is_none() && !job.low_memory && job.view.is_empty());
    ensure!(graph_hash_for_job(job) == output.graph_hash);
    ensure!(
        output.sha256 == format!("{:x}", Sha256::digest(&data))
            && seen.insert(output.sha256.clone())
    );
    ensure!(image::load_from_memory(&data)?.dimensions() == (job.width, job.height));
    Ok(())
}

pub(super) fn run(engine: &Engine, root: &Path, generate: bool) -> Result<()> {
    let baseline: Snapshot = serde_json::from_slice(&fs::read(root.join("jobs.json"))?)?;
    let p = &baseline.project;
    let pid = &p.id;
    let studio = &engine.studio;
    // Later comparisons append their own jobs to this same test project.
    // A P1 report still covers the original v1/v2 slices only.
    let p1_snapshot = || -> Result<Snapshot> {
        let mut snapshot = studio.snapshot(pid)?;
        if snapshot.project.version > 2 {
            ensure!(snapshot.jobs.len() >= 25);
            snapshot.jobs.truncate(25);
            snapshot.project = studio
                .style_history(pid)?
                .into_iter()
                .find(|p| p.version == 2)
                .context("v2 누락")?;
        }
        Ok(snapshot)
    };
    let now = p1_snapshot()?;
    ensure!(
        generate || (now.jobs.len() == 25 && now.project.version == 2),
        "P1 시험을 완료한 후 보고서를 생성하세요."
    );
    ensure!(p.name == "바람곶 항해일지" && p.version == 1 && baseline.jobs.len() == 12);
    ensure!(
        (12..=25).contains(&now.jobs.len()) && !now.paused && matches!(now.project.version, 1 | 2)
    );
    let mut hashes = HashSet::new();
    for (i, (a, b)) in baseline.jobs.iter().zip(&now.jobs).enumerate() {
        check(root, pid, b, &mut hashes)?;
        ensure!(
            a.id == b.id
                && a.prompt == b.prompt
                && a.seed == b.seed
                && a.base_prompt == b.base_prompt
        );
        ensure!(a.seed == (43101 + (i / 2) * 10 + i % 2).to_string() && b.version == 1);
        ensure!(a.output.as_ref().is_some_and(
            |o| o.graph_hash == graph_hash() && o.sha256 == b.output.as_ref().unwrap().sha256
        ));
    }
    if now.jobs.len() == 12 {
        ensure!(now.project.version == 1);
        println!("P0 백업 {}", studio.backup_project(pid)?.id);
        support::generate(
            engine,
            pid,
            json!({
                "kind":"background","width":1024,"height":1024,"seeds":["43161"],
                "projectStyle":true,"views":[""],"prompt":ANCHOR
            }),
        )?;
    }
    let snapshot = p1_snapshot()?;
    let anchor = &snapshot.jobs[12];
    check(root, pid, anchor, &mut hashes)?;
    ensure!(anchor.version == 1 && anchor.base_prompt == ANCHOR && anchor.seed == "43161");
    let project = if snapshot.project.version == 1 {
        ensure!(snapshot.jobs.len() == 13);
        if anchor.latest_review_status.is_none() {
            studio.review_asset(
                pid,
                &anchor.id,
                ReviewInput {
                    status: "approved".into(),
                    actor: "style_check".into(),
                    checklist: vec!["시험용 정물화의 원본 크기와 해시 확인".into()],
                    notes: "서로 다른 대상에 공통으로 사용할 시험용 화풍 이미지".into(),
                },
            )?;
        }
        let reference = studio.derive_style_reference(pid, &anchor.id)?;
        let mut style = p.style.clone();
        style.style_reference_id = Some(reference.id);
        studio.save_project(
            pid,
            ProjectInput {
                name: p.name.clone(),
                genre: p.genre.clone(),
                aspect: p.aspect.clone(),
                style,
            },
        )?
    } else {
        snapshot.project
    };
    let rid = project
        .style
        .style_reference_id
        .as_deref()
        .context("기준 화풍 이미지 누락")?;
    let reference = studio.reference(pid, rid)?;
    ensure!(
        reference.sha256 == anchor.output.as_ref().unwrap().sha256
            && project.version == 2
            && fs::read(studio.reference_path(pid, rid)?)?
                == fs::read(root.join(png(pid, anchor)))?
    );
    ensure!(project.style.apply_to_prompt("")? == p.style.apply_to_prompt("")?);
    println!("화풍 기준 {rid} · {}", png(pid, anchor));
    for (i, original) in baseline.jobs.iter().enumerate() {
        let body = json!({
            "kind":original.kind, "width":original.width, "height":original.height,
            "projectStyle":true, "version":2, "views":[""],"seeds":[original.seed],
            "prompt":original.base_prompt
        });
        let candidate = if let Some(job) = snapshot.jobs.get(13 + i) {
            let mut batch = body;
            batch["batchId"] = json!(job.batch_id);
            batch["mode"] = json!("real");
            batch["excluded"] = json!([]);
            let preview = studio.preview(pid, &serde_json::from_value(batch)?)?;
            ensure!(preview.len() == 1 && preview[0].prompt == job.prompt);
            job.clone()
        } else {
            ensure!(generate);
            support::generate(engine, pid, body)?.remove(0)
        };
        check(root, pid, &candidate, &mut hashes)?;
        ensure!(candidate.version == 2 && candidate.style_reference_id.as_deref() == Some(rid));
        ensure!(
            candidate.seed == original.seed
                && candidate.kind == original.kind
                && (candidate.width, candidate.height) == (original.width, original.height)
        );
        ensure!(
            candidate.base_prompt == original.base_prompt
                && candidate.prompt.ends_with(&original.prompt)
        );
        ensure!(
            candidate.output.as_ref().unwrap().model_hash
                == original.output.as_ref().unwrap().model_hash
        );
        println!(
            "P0 ↔ P1 {}/12 · {} · {}",
            i + 1,
            original.seed,
            png(pid, &candidate)
        );
    }
    let results = p1_snapshot()?;
    let jobs = &results.jobs[13..];
    ensure!(jobs.len() == 12 && hashes.len() == 25);
    fs::write(
        root.join("p1-jobs.json"),
        serde_json::to_vec_pretty(&results)?,
    )?;
    sheet(root, pid, &jobs[..6], "p1-characters", 6, 260, 380)?;
    sheet(root, pid, &jobs[6..], "p1-backgrounds", 2, 640, 360)?;
    sheet(
        root,
        pid,
        std::slice::from_ref(anchor),
        "style-source",
        1,
        360,
        360,
    )?;
    let people = [&baseline.jobs[..6], &jobs[..6]].concat();
    sheet(root, pid, &people, "paired-characters", 6, 260, 380)?;
    let places: Vec<_> = baseline.jobs[6..]
        .as_chunks::<2>()
        .0
        .iter()
        .zip(jobs[6..].as_chunks::<2>().0)
        .flat_map(|(a, b)| a.iter().chain(b))
        .cloned()
        .collect();
    sheet(root, pid, &places, "paired-backgrounds", 4, 400, 225)?;
    let mut html = include_str!("style_comparison.html").replace("{{anchor}}", &png(pid, anchor));
    html = html.replace("{{palette}}", &palette::summary(root, &results)?);
    for (i, (a, b)) in baseline.jobs.iter().zip(jobs).enumerate() {
        let name = PEOPLE.iter().chain(&PLACES).nth(i / 2).unwrap().0;
        writeln!(
            html,
            "<section class=\"{}\"><h2>{name} · {}</h2><div>",
            a.kind, a.seed
        )?;
        for (phase, job) in [("P0", a), ("P1", b)] {
            let path = png(pid, job);
            let prompt = job
                .prompt
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            writeln!(
                html,
                r#"<figure><a href="{path}"><img src="{path}" alt="{phase} {name}" loading="lazy"></a><figcaption>{phase} · {} × {} · {:.1}초</figcaption><details><summary>최종 프롬프트</summary><p>{prompt}</p></details></figure>"#,
                job.width,
                job.height,
                job.output.as_ref().unwrap().elapsed_ms as f64 / 1000.0
            )?;
        }
        html.push_str("</div></section>\n");
    }
    fs::write(root.join("compare.html"), html)?;
    println!("검증 완료 · {}", root.join("compare.html").display());
    Ok(())
}
