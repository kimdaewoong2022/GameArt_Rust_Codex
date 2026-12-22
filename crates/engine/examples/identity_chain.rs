//! Isolated, opt-in regression for an approved outfit and poses with expressions.
//! Each group of arguments is: reference.png face_x face_y face_size
#[path = "support/server_args.rs"]
mod server_args;
mod support;

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, graph_hash_for_job, identity, import_reference};
use gameart_studio::{CHARACTER_VIEWS, Job, PortraitCrop, Reference, ReviewInput};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use uuid::Uuid;

const WALK: &str = "Full body, dynamic walking pose, mid-stride.";
const RUN: &str = "Full body, running pose with natural balance.";
const POSE: &str = "Keep the same outfit, accessories and illustration style.";
const FACE: &str = "Keep the same hairstyle and facial proportions.";
const OUTFIT: &str = "Change only the clothing in the reference image. They wear a cropped windbreaker with oversized sleeves and tapered cargo pants. Preserve the character's identity, proportions and all other design details.";

struct Trial {
    engine: Engine,
    folder: PathBuf,
    seed: String,
    low: bool,
    rows: Vec<Value>,
}

impl Trial {
    fn approve(&self, pid: &str, j: &Job) -> Result<()> {
        self.engine.studio.review_asset(
            pid,
            &j.id,
            ReviewInput {
                actor: "QA fixture".into(),
                status: "approved".into(),
                checklist: vec!["파생 경로 시험".into()],
                notes: "Isolated test only".into(),
            },
        )?;
        Ok(())
    }

    fn generate(
        &mut self,
        pid: &str,
        reference: &Reference,
        crop: PortraitCrop,
        name: &str,
        view: &str,
    ) -> Result<Job> {
        let (width, height) = if self.low { (624, 912) } else { (832, 1216) };
        let (mode, prompt) = match view {
            "" => ("outfit", OUTFIT),
            WALK | RUN => ("pose", POSE),
            _ => ("expression", FACE),
        };
        let j = support::generate(
            &self.engine,
            pid,
            json!({
                "referenceId":reference.id,"parentJobId":reference.parent_job_id,
                "projectStyle":true,"width":width,"height":height,
                "seeds":[self.seed],"views":[view],"prompt":prompt,"lowMemory":self.low,
                "identity":{"mode":mode,"face":crop,"anchorId":reference.id}
            }),
        )?
        .remove(0);
        let db = &self.engine.studio;
        let start = Instant::now();
        while db.job(pid, &j.id)?.quality.as_deref() == Some("검사 대기") {
            ensure!(start.elapsed() < Duration::from_secs(480), "검사 시간 초과");
            if !self.engine.tick(pid)? {
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        let j = db.job(pid, &j.id)?;
        let output = j.output.as_ref().context("생성 실패")?;
        ensure!(
            j.reference_id.as_ref() == Some(&reference.id)
                && j.parent_job_id == reference.parent_job_id
                && output.graph_hash == graph_hash_for_job(&j)
        );
        let (origin, face) = db
            .identity_origin(pid, &reference.id)?
            .unwrap_or((reference.clone(), crop));
        let original = image::open(db.reference_path(pid, &origin.id)?)?.into_rgb8();
        let src = image::open(db.reference_path(pid, &reference.id)?)?.into_rgb8();
        let generated = image::open(db.image_path(pid, &j.id)?)?.into_rgb8();
        let check = identity::compare(&original, &generated, face)?;
        ensure!(
            generated.dimensions() == (width, height)
                && j.identity_score == Some(check.score)
                && j.identity_match == Some(check.located)
        );
        let stats = if mode == "expression" {
            let stats = identity::expression_stats(&src, &generated, crop)?;
            ensure!(stats.altered == 0, "표정 변경 시 외부 변경");
            Some(json!({"exterior":stats.exterior,"altered":stats.altered,"changed":stats.changed}))
        } else {
            None
        };
        if mode == "outfit" {
            ensure!(
                identity::head_preserved(&src, &generated, crop),
                "의상 변경 시 얼굴 확인 필요"
            );
        }
        println!("{name} {:?} {stats:?}", j.quality);
        self.rows.push(
            json!({"name":name,"project":pid,"reference":reference,"origin":origin,
            "face":face,"job":j,"stats":stats}),
        );
        fs::write(
            self.folder.join("results.json"),
            serde_json::to_vec_pretty(&self.rows)?,
        )?;
        Ok(j)
    }

    fn run(&mut self, args: &[String; 4]) -> Result<()> {
        let pid = self
            .engine
            .studio
            .create_project(serde_json::from_value(json!({
                "name":"동일 인물 · 의상 파생 시험","genre":"RPG","aspect":"13:19",
                "style":{"palette":"","line":"","detail":"","lighting":"","exclusions":""}
            }))?)?
            .id;
        let pid = pid.as_str();
        let root = import_reference(
            &self.engine.studio,
            pid,
            "front.png",
            &STANDARD.encode(fs::read(&args[0])?),
            true,
        )?;
        let face = PortraitCrop {
            x: args[1].parse()?,
            y: args[2].parse()?,
            size: args[3].parse()?,
        };
        println!("Project {pid} {}", root.id);
        let outfit = self.generate(pid, &root, face, "outfit", "")?;
        self.approve(pid, &outfit)?;
        let clothes = self.engine.studio.derive_reference(pid, &outfit.id)?;
        let outfit_face = outfit.identity_match.context("의상 얼굴 비교 실패")?;
        ensure!(clothes.sha256 == outfit.output.context("의상 원본 없음")?.sha256);
        // Before the fix a pose derived from an outfit used the initial PNG.
        let old = self.generate(pid, &root, face, "old_run", RUN)?;
        let walk = self.generate(pid, &clothes, outfit_face, "walk", WALK)?;
        let run = self.generate(pid, &clothes, outfit_face, "run", RUN)?;
        ensure!(old.prompt == run.prompt && old.seed == run.seed);
        for (name, view) in ["smile", "surprise", "frown"]
            .into_iter()
            .zip(&CHARACTER_VIEWS[3..])
        {
            self.generate(pid, &clothes, outfit_face, name, view)?;
        }
        for (pose, name, view) in [
            (&walk, "walk_smile", CHARACTER_VIEWS[3]),
            (&run, "run_surprise", CHARACTER_VIEWS[4]),
        ] {
            self.approve(pid, pose)?;
            let body = self
                .engine
                .studio
                .derive_expression_reference(pid, &pose.id)?;
            ensure!(body.sha256 == pose.output.as_ref().context("포즈 원본 없음")?.sha256);
            let expression = self.generate(
                pid,
                &body,
                pose.identity_match.context("포즈 얼굴 비교 실패")?,
                name,
                view,
            )?;
            self.approve(pid, &expression)?;
            ensure!(
                self.engine.studio.derive_reference(pid, &pose.id)?.id == clothes.id
                    && self.engine.studio.derive_reference(pid, &expression.id)?.id == clothes.id
            );
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    let mut inputs = std::env::args().skip(1);
    let target = server_args::parse(&mut inputs)?;
    let mut args = inputs.collect::<Vec<_>>();
    let low = args.iter().any(|s| s == "--low");
    let seed = args
        .iter()
        .find_map(|s| s.strip_prefix("--seed="))
        .unwrap_or("1120409352")
        .parse::<u64>()?
        .to_string();
    args.retain(|s| s != "--low" && !s.starts_with("--seed="));
    let (groups, rest) = args.as_chunks::<4>();
    ensure!(
        !groups.is_empty() && rest.is_empty(),
        "[--low] [--seed=N] <front.png> <x> <y> <size> [...]"
    );
    let folder = std::env::current_dir()?
        .join(".local/identity-chain")
        .join(Uuid::new_v4().to_string());
    let engine = Engine::open(&folder)?;
    println!("QA {}", folder.display());
    let report = engine.diagnose(target)?;
    ensure!(
        if low {
            report.low_memory_edit_ready
        } else {
            report.edit_ready
        },
        "참조 편집 환경 점검 필요 {:?}",
        report.checks
    );
    let mut trial = Trial {
        engine,
        folder,
        seed,
        low,
        rows: Vec::new(),
    };
    for args in groups {
        trial.run(args)?;
    }
    Ok(())
}
