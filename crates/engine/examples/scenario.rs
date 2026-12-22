//! Isolated release rehearsal. All reviews and rights decisions are synthetic.
//! No connection to the desktop's existing projects, approvals or delivery directories.
#[path = "support/server_args.rs"]
mod server_args;
use anyhow::{Context, Result, ensure};
use gameart_engine::{Delivery, Engine, deliver};
use gameart_studio::{Job, ReviewInput, RightsInput, Studio};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const ACTOR: &str = "QA fixture · not a commercial approval";
const CHARACTER: &str = "A small full-body character in the center of a tall page of cream paper, occupying only 75 percent of the frame height. One original adult lighthouse keeper, standing, both boots and top of head fully visible with plenty of empty margin. A friendly face with freckles, short silver hair, moss green knee-length raincoat with a mustard hood, dark trousers, brown boots. One small brass lantern hangs from a belt at the keeper's own left hip. Front-facing, both arms relaxed. Expressive hand-painted gouache game character, simple clean ink outline, muted palette, amber dawn rim light.";
const LANDSCAPE: &str = "Side scrolling game environment, coastal hamlet. A single white lighthouse with a green dome on a high stone platform rises on the left third. Terraced village with green rooftops on the cliff, pine trees in the middle distance. A turquoise bay opens on the right. Wide level paved path across the entire lower quarter. Clear daylight on a cloudless day. Paper grain, soft gouache, delicate ink lines, warm luminous atmosphere, no people, unobstructed sky.";

fn request(engine: &Engine, pid: &str, mut input: Value) -> Result<()> {
    input["batchId"] = json!(Uuid::new_v4().to_string());
    input["mode"] = json!("real");
    input["version"] = json!(1);
    input["excluded"] = json!([]);
    let batch = serde_json::from_value(input)?;
    let count = engine.studio.preview(pid, &batch)?.len();
    engine.enqueue(pid, batch)?;
    for _ in 0..count {
        let deadline = Instant::now() + Duration::from_secs(90);
        while !engine.tick(pid)? {
            ensure!(Instant::now() < deadline, "대기열 확인 필요");
            thread::sleep(Duration::from_millis(250));
        }
        let snapshot = engine.studio.snapshot(pid)?;
        let j = snapshot
            .jobs
            .iter()
            .rev()
            .find(|j| j.state != "queued")
            .context("완료 건 없음")?;
        ensure!(j.state == "succeeded", "작업 실패 · {} · {}", j.id, j.state);
        println!(
            "{} {} {} {}ms",
            j.seed,
            j.view,
            j.id,
            j.output.as_ref().context("결과 없음")?.elapsed_ms
        );
    }
    Ok(())
}

fn assess(db: &Studio, pid: &str, j: &Job, status: &str) -> Result<()> {
    db.review_asset(
        pid,
        &j.id,
        ReviewInput {
            status: status.into(),
            checklist: vec!["QA 기능 시험".into()],
            actor: ACTOR.into(),
            notes: "기능 검증용 가상 판정. 납품 금지.".into(),
        },
    )?;
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = "bases, derive 또는 verify를 지정하세요.";
    let step = args.next().context(usage)?;
    let target = match step.as_str() {
        "bases" | "derive" => Some(server_args::parse(&mut args)?),
        "verify" => None,
        _ => anyhow::bail!(usage),
    };
    let session = if step == "bases" {
        Uuid::new_v4().to_string()
    } else {
        Uuid::parse_str(&args.next().context("시험 번호 누락")?)?.to_string()
    };
    let picks: Vec<_> = args.collect();
    ensure!(
        matches!(
            (step.as_str(), picks.len()),
            ("bases", 0) | ("derive", 2) | ("verify", 3)
        ),
        "단계별 후보 번호 개수를 확인하세요."
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local/scenarios")
        .canonicalize()
        .or_else(|_| -> std::io::Result<PathBuf> {
            let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.local/scenarios");
            fs::create_dir_all(&p)?;
            p.canonicalize()
        })?;
    let path = root.join(&session);
    println!("session {session}");
    let engine = Engine::open(&path)?;
    let db = &engine.studio;
    if let Some(target) = target {
        let report = engine.diagnose(target)?;
        ensure!(
            report.ready && report.edit_ready,
            "생성 및 편집 환경을 확인하세요."
        );
    }
    if step == "bases" {
        let pid=db.create_project(serde_json::from_value(json!({
            "name":"QA fixture · 17","genre":"어드벤처","aspect":"16:9",
            "style":{"palette":"green ochre","line":"ink","detail":"paper","lighting":"golden","exclusions":"logos"}
        }))?)?.id;
        println!("project {pid}");
        request(
            &engine,
            &pid,
            json!({"kind":"character","width":832,"height":1216,"views":[""],"seeds":["8101","8102","8103","8104"],
            "prompt":CHARACTER,"locks":{"hair":"short silver hair","equipment":"brass lantern on the left hip","outfit":"moss green coat with mustard hood"}}),
        )?;
        request(
            &engine,
            &pid,
            json!({"kind":"background","width":1280,"height":720,"views":[""],"seeds":["8201","8202"],
            "prompt":LANDSCAPE,"locks":{"camera":"fixed side view","place":"white lighthouse on the left cliff and bay to the right"},
            "scene":{"time":"clear daylight","foreground":"level stone walkway","playArea":"clear bottom quarter"}}),
        )?;
        return Ok(());
    }
    let projects = db.projects()?;
    let pid = &projects
        .iter()
        .find(|p| p.name == "QA fixture · 17")
        .context("시험 프로젝트 없음")?
        .id;
    let jobs = db.snapshot(pid)?.jobs;
    if step == "derive" {
        ensure!(jobs.len() == 6, "기준 후보 6건 필요");
        let c: usize = picks[0].parse().context("전신 번호 1~4")?;
        let b: usize = picks[1].parse().context("낮 번호 1~2")?;
        ensure!(
            (1..=4).contains(&c) && (1..=2).contains(&b),
            "기준본 번호 오류"
        );
        for (i, j) in jobs.iter().enumerate() {
            assess(
                db,
                pid,
                j,
                if i + 1 == c || i + 1 == b + 4 {
                    "approved"
                } else {
                    "rejected"
                },
            )?;
        }
        let character = db.derive_reference(pid, &jobs[c - 1].id)?;
        let scene = db.derive_reference(pid, &jobs[b + 3].id)?;
        request(
            &engine,
            pid,
            json!({"kind":"character","width":832,"height":1216,
            "views":["Face the viewer directly.","Show a strict side view looking left on the page. Keep the large mustard hood up, covering the head with the face peeking out. Show the brass lantern hanging at the belt beside the hand.","Back view only. Face completely away, showing the uninterrupted mustard yellow hood covering the entire head, no hair visible. Hang the brass lantern on the viewer's LEFT edge of the belt, on the left side of the page. Show the back of both boots."],
            "seeds":["8301","8302"],"referenceId":character.id,"prompt":"Rotate the illustrated lighthouse keeper in place. Keep the same height and empty space above the head. Keep the yellow hood pulled up over the head like the reference, and the same outfit, boots and cream backdrop. One full-body figure with both feet visible."}),
        )?;
        request(
            &engine,
            pid,
            json!({"kind":"character","width":1024,"height":1024,"views":["A gentle smile.","A startled expression.","A serious frown."],
            "seeds":["8401"],"referenceId":character.id,"prompt":"Paint a close-up head and shoulders portrait of the same keeper, looking forward with the same hairstyle and clothing. Preserve face shape, colors and line work. Center the eyes slightly above the middle."}),
        )?;
        for (time, weather, seed) in [
            ("moonlit night", "clear", "8501"),
            ("morning", "coastal fog", "8502"),
        ] {
            request(
                &engine,
                pid,
                json!({"kind":"background","width":1280,"height":720,"views":[""],"seeds":[seed],"referenceId":scene.id,
                "scene":{"time":time,"weather":weather},"prompt":"Keep all buildings, horizon, shoreline and path in their exact original positions. Change only light, time and weather, softly illuminating windows. Preserve the illustrated game art style."}),
            )?;
        }
        return Ok(());
    }
    ensure!(step == "verify" && jobs.len() == 17, "17건 필요");
    verify(db, pid, &jobs, &picks)
}

fn decision(key: &str, status: &str) -> RightsInput {
    RightsInput {
        key: key.into(),
        status: status.into(),
        scope: "delivery".into(),
        actor: ACTOR.into(),
        origin: "Synthetic test only".into(),
        evidence: "NOT LICENSED FOR DISTRIBUTION. Control flow test only.".into(),
        attribution: "QA only. Do not distribute.".into(),
        expires_at: None,
    }
}
fn verify(db: &Studio, pid: &str, jobs: &[Job], picks: &[String]) -> Result<()> {
    ensure!(
        picks.len() == 3 && picks.iter().all(|s| s == "1" || s == "2"),
        "각 방향별 후보 번호 1 또는 2를 지정하세요."
    );
    let mut chosen = Vec::new();
    for (i, j) in jobs.iter().enumerate() {
        ensure!(j.state == "succeeded", "미완료 작업");
        let selected = match i {
            0..=5 => j.latest_review_status.as_deref() == Some("approved"),
            6..=11 => picks[(i - 6) / 2] == (1 + i % 2).to_string(),
            _ => true,
        };
        if i >= 6 {
            assess(db, pid, j, if selected { "approved" } else { "rejected" })?;
        }
        if selected {
            chosen.push(j);
        }
    }
    ensure!(chosen.len() == 10, "시험 채택 수 오류");
    let mut items = Vec::new();
    for (j, name) in chosen.iter().zip([
        "keeper", "day", "front", "left", "back", "smile", "surprise", "serious", "night", "mist",
    ]) {
        let portrait = j.width == 1024;
        let bg = j.kind == "background";
        items.push(json!({"jobId":j.id,"name":name,"format":if bg{"webp"}else{"png"},
            "width":if portrait{512}else{j.width},"height":if portrait{512}else{j.height},
            "fit":if portrait{"pad"}else{"original"},"cropConfirmed":false,"pivot":[0.5,if bg||portrait{0.5}else{0.95}],"mask":null,"edgeConfirmed":false,"framingConfirmed":true}));
    }
    let profile = |name: &str| -> Result<Delivery> {
        Ok(serde_json::from_value(
            json!({"name":name,"actor":ACTOR,"items":items}),
        )?)
    };
    ensure!(
        deliver(db, pid, profile("not-reviewed")?).is_err(),
        "미검토 납품 통과 오류"
    );
    for j in &chosen {
        for source in db.rights(pid, &j.id)?.sources {
            if source.history.is_empty() {
                db.record_rights(pid, &j.id, decision(&source.key, "approved"))?;
            }
        }
    }
    let result = deliver(db, pid, profile("qa-only")?)?;
    ensure!(
        fs::read_dir(result.join("delivery"))?.count() == 12,
        "산출물 수 오류"
    );
    println!("export {}", result.display());
    let backup = db.backup_project(pid)?;
    let restore = db.restore_project(&backup.id)?;
    let restored = db.snapshot(&restore.id)?;
    ensure!(
        restored.paused && restored.jobs.len() == 17,
        "복구 작업 수 오류"
    );
    ensure!(
        !db.rights(&restore.id, &chosen[0].id)?.blockers.is_empty()
            && deliver(db, &restore.id, profile("stale-approval")?).is_err(),
        "복원된 권리 판정 재검토 누락"
    );
    for j in &chosen {
        let after = db.job(&restore.id, &j.id)?;
        ensure!(
            after.parent_job_id == j.parent_job_id
                && after.output.unwrap().sha256 == j.output.as_ref().unwrap().sha256,
            "원본 또는 부모 관계 불일치"
        );
    }
    let key = format!("asset:{}", chosen[0].id);
    db.record_rights(pid, &chosen[0].id, decision(&key, "revoked"))?;
    let blockers = db.rights(pid, &chosen[2].id)?.blockers;
    ensure!(
        !blockers.is_empty() && db.rights(pid, &chosen[1].id)?.blockers.is_empty(),
        "철회 전파 오류"
    );
    ensure!(
        deliver(db, pid, profile("after-revocation")?).is_err(),
        "철회 후 납품 통과 오류"
    );
    println!(
        "17 jobs; 10 selections; {} backup files; restoration and revocation passed",
        backup.files
    );
    Ok(())
}
