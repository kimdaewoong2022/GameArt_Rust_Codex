//! Two unseen subjects serve as art direction examples, never as comparison targets.
use super::{compare, support};
#[path = "style_report.rs"]
mod report;
use anyhow::{Result, ensure};
use gameart_engine::Engine;
use gameart_studio::{ProjectInput, ReviewInput, Snapshot};
use serde_json::json;
use std::{collections::HashSet, fs, path::Path};

const SOURCES: [(&str, u32, u32, &str, &str); 2] = [
    (
        "character",
        832,
        1216,
        "43171",
        "One full-length character for a coastal adventure game. A harbor postwoman with curly chestnut hair, navy sailor jacket, muted sea-green trousers, a small coral kerchief, ivory mail satchel and short brown boots. Standing frontally on plain warm ivory paper. Single figure centered, boots visible.",
    ),
    (
        "background",
        1280,
        720,
        "43181",
        "Side-scrolling coastal adventure game environment. A quiet stone tide mill beside an inlet of the sea. A wooden waterwheel, a low dark slate roof, ivory plaster walls, a small coral door. Sea-green water, dark pines, softly painted sky. A broad empty horizontal path in the foreground. Uninhabited.",
    ),
];

pub(super) fn run(engine: &Engine, root: &Path, mode: &str) -> Result<()> {
    let old: Snapshot = serde_json::from_slice(&fs::read(root.join("p1-jobs.json"))?)?;
    let pid = &old.project.id;
    let studio = &engine.studio;
    let now = studio.snapshot(pid)?;
    ensure!(
        old.project.name == "바람곶 항해일지" && old.project.version == 2 && old.jobs.len() == 25
    );
    ensure!(
        !now.paused && (25..=51).contains(&now.jobs.len()) && matches!(now.project.version, 2..=4)
    );
    ensure!(mode != "report" || (now.jobs.len() == 51 && now.project.version == 4));
    let mut seen = HashSet::new();
    for (a, b) in old.jobs.iter().zip(&now.jobs) {
        ensure!(
            a.id == b.id
                && a.prompt == b.prompt
                && a.seed == b.seed
                && a.version == b.version
                && a.base_prompt == b.base_prompt
        );
        compare::check(root, pid, b, &mut seen)?;
        ensure!(
            a.output
                .as_ref()
                .is_some_and(|o| o.sha256 == b.output.as_ref().unwrap().sha256)
        );
    }
    if now.jobs.len() == 25 {
        ensure!(now.project.version == 2);
        println!("P1 백업 {}", studio.backup_project(pid)?.id);
    }
    for (i, (kind, w, h, seed, prompt)) in SOURCES.iter().enumerate() {
        let job = if let Some(existing) = now.jobs.get(25 + i) {
            existing.clone()
        } else {
            ensure!(mode != "report" && now.project.version == 2);
            support::generate(
                engine,
                pid,
                json!({
                    "kind":kind,"width":w,"height":h,"seeds":[seed],"views":[""],
                    "prompt":prompt,"projectStyle":true,"version":1
                }),
            )?
            .remove(0)
        };
        compare::check(root, pid, &job, &mut seen)?;
        ensure!(
            job.version == 1
                && job.kind == *kind
                && job.seed == *seed
                && job.base_prompt == *prompt
        );
        println!("기준 그림 {kind} · {}", compare::png(pid, &job));
    }
    if mode == "sources" {
        return Ok(());
    }
    let state = studio.snapshot(pid)?;
    let project = if state.project.version == 2 {
        ensure!(state.jobs.len() == 27 && mode == "generate");
        let mut refs = Vec::new();
        for source in &state.jobs[25..27] {
            if source.latest_review_status.is_none() {
                studio.review_asset(
                    pid,
                    &source.id,
                    ReviewInput {
                        status: "approved".into(),
                        actor: "style_check".into(),
                        notes: "비교 대상과 별개로 만든 화풍 표본".into(),
                        checklist: vec!["원본 해시와 크기, 시드, 별도 소재 확인".into()],
                    },
                )?;
            }
            refs.push(studio.derive_style_reference(pid, &source.id)?.id);
        }
        let mut style = studio.style_at(pid, 1)?;
        style.use_style_swatches = false;
        style.style_reference_id = Some(refs[0].clone());
        style.secondary_style_reference_id = Some(refs[1].clone());
        style.palette_strength = 60;
        studio.save_project(
            pid,
            ProjectInput {
                name: old.project.name.clone(),
                genre: old.project.genre.clone(),
                aspect: old.project.aspect.clone(),
                style,
            },
        )?
    } else {
        state.project
    };
    let ids: Vec<_> = project.style.style_reference_ids().collect();
    ensure!(
        matches!(project.version, 3 | 4)
            && ids.len() == 2
            && ids[0] != ids[1]
            && project.style.palette_strength == 60
    );
    for (id, src) in ids.iter().zip(&state.jobs[25..27]) {
        ensure!(studio.reference(pid, id)?.sha256 == src.output.as_ref().unwrap().sha256);
    }
    for version in 3..=4 {
        let start = if version == 3 { 27 } else { 39 };
        if version == 4 && project.version == 3 {
            ensure!(studio.snapshot(pid)?.jobs.len() == 39 && mode == "generate");
            let mut style = project.style.clone();
            style.use_style_swatches = true;
            let saved = studio.save_project(
                pid,
                ProjectInput {
                    name: old.project.name.clone(),
                    genre: old.project.genre.clone(),
                    aspect: old.project.aspect.clone(),
                    style,
                },
            )?;
            ensure!(saved.version == 4);
        }
        for (i, base) in old.jobs[..12].iter().enumerate() {
            let mut body = json!({
                "kind":base.kind,"width":base.width,"height":base.height,"seeds":[base.seed],
                "views":[""],"prompt":base.base_prompt,"projectStyle":true,"version":version
            });
            let job = if let Some(existing) = state.jobs.get(i + start) {
                body["batchId"] = json!(existing.batch_id);
                body["mode"] = json!("real");
                body["excluded"] = json!([]);
                let preview = studio.preview(pid, &serde_json::from_value(body)?)?;
                ensure!(preview.len() == 1 && preview[0].prompt == existing.prompt);
                existing.clone()
            } else {
                ensure!(mode == "generate");
                support::generate(engine, pid, body)?.remove(0)
            };
            compare::check(root, pid, &job, &mut seen)?;
            ensure!(
                job.version == version
                    && job.use_style_swatches == (version == 4)
                    && job.palette_strength == 60
                    && job.style_reference_ids().eq(ids.iter().copied())
            );
            ensure!(
                job.seed == base.seed
                    && job.kind == base.kind
                    && (job.width, job.height) == (base.width, base.height)
            );
            ensure!(job.base_prompt == base.base_prompt && job.prompt.ends_with(&base.prompt));
            ensure!(
                job.output.as_ref().unwrap().model_hash == base.output.as_ref().unwrap().model_hash
            );
            println!(
                "P2 v{version} {}/12 · {} · {}",
                i + 1,
                job.seed,
                compare::png(pid, &job)
            );
        }
    }
    let latest = studio.snapshot(pid)?;
    ensure!(latest.jobs.len() == 51 && seen.len() == 51);
    fs::write(
        root.join("p2-jobs.json"),
        serde_json::to_vec_pretty(&latest)?,
    )?;
    report::write(studio, root, &latest)
}
