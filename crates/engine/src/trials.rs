//! Explicit real-generation checks use a throwaway project, never the user's queue.
use crate::{
    Engine,
    diagnostics::{self, Diagnosis},
    import_reference, media,
    weights::local_path,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_studio::{ProjectInput, Style};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
    time::Instant,
};
use uuid::Uuid;

const HISTORY: &str = "generation-trials.json";
const LIMIT: usize = 24;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrialRecord {
    pub fingerprint: String,
    #[serde(default)]
    pub low_memory: bool,
    pub width: u32,
    pub height: u32,
    pub edit: bool,
    pub at: u64,
    pub elapsed_ms: u64,
    pub success: bool,
    pub detail: String,
}

fn history(base: &Path) -> Result<Vec<TrialRecord>> {
    let path = base.join(HISTORY);
    local_path(&path)?;
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 65536,
        "시험 기록 크기를 확인하세요."
    );
    let records: Vec<TrialRecord> = serde_json::from_reader(file.take(65537))?;
    ensure!(records.len() <= LIMIT, "시험 기록 개수 초과");
    Ok(records)
}

fn store(base: &Path, records: &[TrialRecord]) -> Result<()> {
    let path = base.join(HISTORY);
    local_path(&path)?;
    let mut temp = tempfile::NamedTempFile::new_in(base)?;
    temp.write_all(&serde_json::to_vec(records)?)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

// A procedural lake scene keeps private artwork and prompts out of all diagnostics.
fn reference_png() -> Result<String> {
    let lake = image::RgbImage::from_fn(768, 512, |x, y| {
        image::Rgb(if y >= 340 {
            [66, 149, 163]
        } else if y > 92 + x.abs_diff(568) * 4 / 5 || y > 216 + x.abs_diff(304) * 2 / 3 {
            [42, 78, 107]
        } else if x.abs_diff(160).pow(2) + y.abs_diff(148).pow(2) <= 76 * 76 {
            [245, 105, 57]
        } else {
            [254, 221, 173]
        })
    });
    let mut png = Cursor::new(Vec::new());
    lake.write_to(&mut png, image::ImageFormat::Png)?;
    Ok(STANDARD.encode(png.into_inner()))
}

fn trial_project(engine: &Engine) -> Result<String> {
    Ok(engine
        .studio
        .create_project(ProjectInput {
            name: "환경 점검".into(),
            genre: "풍경".into(),
            aspect: "1:1".into(),
            style: Style {
                style_reference_id: None,
                secondary_style_reference_id: None,
                palette_strength: 0,
                use_style_swatches: false,
                technique: String::new(),
                palette: "노을".into(),
                line: "연필".into(),
                detail: "수채화".into(),
                lighting: "해질녘".into(),
                exclusions: "문자".into(),
            },
        })?
        .id)
}

fn prepare(engine: &Engine, width: u32, height: u32, edit: bool) -> Result<String> {
    let pid = trial_project(engine)?;
    let reference = if edit {
        Some(import_reference(&engine.studio, &pid, "lake.png", &reference_png()?, true)?.id)
    } else {
        None
    };
    let prompt = if edit {
        "Repaint this lake at sunset in gouache. Keep the mountain silhouettes. Add pine trees and reflections."
    } else {
        "A tranquil mountain lake at sunset, reflected pine trees, orange sun, gouache landscape on paper, no lettering."
    };
    let batch = serde_json::from_value(serde_json::json!({
        "batchId":Uuid::new_v4().to_string(), "version":1, "kind":"background", "mode":"real",
        "prompt":prompt, "width":width, "height":height, "views":[""], "seeds":["706115"],
        "excluded":[], "referenceId":reference, "lowMemory":engine.settings().low_memory,
    }))?;
    engine.enqueue(&pid, batch)?;
    Ok(pid)
}

fn verify_saved(engine: &Engine, pid: &str) -> Result<()> {
    let jobs = engine.studio.snapshot(pid)?.jobs;
    ensure!(jobs.len() == 1, "시험 작업 개수 오류");
    let job = &jobs[0];
    let bytes = media::checked(&engine.studio, pid, job)?;
    media::decode(&bytes, job)?;
    if let Some(rid) = &job.reference_id {
        let (source, _) = crate::reference::checked(&engine.studio, pid, rid)?;
        ensure!(
            source.sha256 != crate::weights::hash(&bytes),
            "참조 원본과 동일한 시험 결과"
        );
    }
    Ok(())
}

impl Engine {
    // A different window briefly owns the GPU lock even during its idle queue scan.
    // Wait only on an unclaimed local job. Never repeat a POST after an error.
    fn tick_trial(&self, pid: &str, job_id: &str) -> Result<bool> {
        let started = Instant::now();
        loop {
            if self.tick(pid)? {
                return Ok(true);
            }
            let job = self.studio.job(pid, job_id)?;
            if job.state != "queued" || job.attempt != 0 || started.elapsed().as_secs() >= 3 {
                return Ok(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(125));
            let queue = crate::comfy::Local::new(self.settings().comfy_port)?.read("/prompt")?;
            if queue["exec_info"]["queue_remaining"].as_u64() != Some(0) {
                return Ok(false);
            }
        }
    }

    pub(crate) fn attach_history(&self, report: &mut Diagnosis) {
        match history(&self.base) {
            Ok(records) => report.trials = records,
            Err(_) => report.checks.push(diagnostics::Check {
                name: "시험 생성 기록".into(), status: "warning",
                detail: "generation-trials.json을 읽을 수 없습니다. 기존 기록을 별도 보관하고 다시 점검하세요.".into(),
            }),
        }
        for (id, reason) in self.studio.unavailable_projects() {
            report.checks.push(diagnostics::Check {
                name: "프로젝트 열기 보류".into(), status: "warning",
                detail: format!("프로젝트 {id} · {reason} 원본 폴더를 보관하고, 백업·복원에서 정상 백업을 새 프로젝트로 복원하세요."),
            });
        }
        for (id, version) in self.studio.unsupported_projects() {
            report.checks.push(diagnostics::Check {
                name: "프로젝트 열기 보류".into(), status: "warning",
                detail: format!("프로젝트 {id} · DB v{version} · 현재 앱 지원 v1~v{}. 원본을 보존했습니다. 해당 DB 버전을 지원하는 앱으로 열거나 백업을 별도 프로젝트로 복원하세요.", gameart_studio::Studio::SCHEMA_VERSION),
            });
        }
    }

    /// Serialize with settings changes. A stale environment must never start a new job.
    pub fn generation_trial(
        &self,
        fingerprint: &str,
        width: u32,
        height: u32,
        edit: bool,
    ) -> Result<Diagnosis> {
        ensure!(
            [width, height]
                .into_iter()
                .all(|v| (512..=1536).contains(&v) && v % 16 == 0)
                && width * height <= 1_572_864,
            "가로·세로는 512~1536 사이 16의 배수, 면적은 1,572,864픽셀 이하로 지정하세요."
        );
        let _serial = self
            .inspection
            .try_lock()
            .map_err(|_| anyhow::anyhow!("환경 점검 또는 시험 생성이 이미 진행 중입니다."))?;
        let before = self.verified.lock().unwrap().clone();
        ensure!(
            before.allowed() && before.fingerprint == fingerprint,
            "환경이 변경되었습니다. 다시 점검하세요."
        );
        let (report, current) = diagnostics::inspect(&self.base, before.settings.clone(), &before)?;
        *self.verified.lock().unwrap() = current.clone();
        ensure!(
            report.fingerprint == fingerprint
                && current.supports(edit, current.settings.low_memory),
            "선택한 생성 방식 또는 환경이 변경되었습니다. 다시 점검하세요."
        );
        let mut records =
            history(&self.base).context("기존 시험 기록을 보관하고 다시 시도하세요.")?;
        let temp = tempfile::Builder::new()
            .prefix("trial-")
            .tempdir_in(&self.base)?;
        let trial = Self::open(temp.path())?;
        *trial.verified.lock().unwrap() = current.clone();
        let pid = prepare(&trial, width, height, edit)?;
        let queue = crate::comfy::Local::new(current.settings.comfy_port)?.read("/prompt")?;
        ensure!(
            queue["exec_info"]["queue_remaining"].as_u64() == Some(0),
            "ComfyUI 대기열이 비어 있음을 확인할 수 없습니다. 실행 중인 작업을 마친 뒤 다시 시험하세요."
        );
        let job = trial
            .studio
            .snapshot(&pid)?
            .jobs
            .into_iter()
            .next()
            .context("시험 작업 없음")?;
        records.insert(0, TrialRecord {
            fingerprint: fingerprint.into(), width, height, edit, low_memory: current.settings.low_memory,
            at: crate::comfy::now_ms(), elapsed_ms: 0, success: false,
            detail: format!("완료 미확인 · ComfyUI에서 작업 {}의 이력을 확인하세요. 자동 재전송하지 않습니다.", job.id),
        });
        records.truncate(LIMIT);
        // Persist the job ID before the first POST, including across an interrupted app.
        store(&self.base, &records)?;
        let started = Instant::now();
        let result = match trial.tick_trial(&pid, &job.id) {
            Ok(true) => verify_saved(&trial, &pid),
            Ok(false) => Err(anyhow::anyhow!(
                "GPU_BUSY · 다른 생성 작업 종료 후 다시 시험하세요."
            )),
            Err(e) => Err(e),
        };
        let record = &mut records[0];
        record.elapsed_ms = started.elapsed().as_millis() as u64;
        match result {
            Ok(()) => {
                record.success = true;
                record.detail = "저장·SHA-256·PNG 디코딩 및 크기 확인".into();
            }
            Err(error) => {
                let failed = trial.studio.job(&pid, &job.id)?;
                if !matches!(failed.state.as_str(), "uncertain" | "needs_review") {
                    record.detail = trial_error(&format!("{error:#}")).into();
                }
            }
        }
        store(&self.base, &records)
            .context("시험 종료 후 기록 저장 실패. 서버 이력을 확인하세요.")?;
        let (mut refreshed, updated) =
            diagnostics::inspect(&self.base, current.settings.clone(), &current)?;
        *self.verified.lock().unwrap() = updated;
        self.attach_history(&mut refreshed);
        Ok(refreshed)
    }
}

fn trial_error(msg: &str) -> &'static str {
    if msg.contains("GPU_BUSY") {
        "GPU_BUSY · 다른 생성 작업 종료 후 다시 시험하세요."
    } else if msg.contains("GPU_OOM") || msg.contains("RAM_OOM") {
        crate::comfy::oom_hint(msg)
    } else if msg.contains("STORAGE_FULL") {
        "STORAGE_FULL · 서버와 앱 저장 공간을 확보하세요."
    } else if msg.contains("SERVER_OFFLINE") {
        "SERVER_OFFLINE · 서버와 포트를 확인하세요."
    } else if msg.contains("GRAPH_INCOMPATIBLE") {
        "GRAPH_INCOMPATIBLE · 노드와 모델 등록을 확인하세요."
    } else if msg.contains("GPU_RUNTIME") {
        "GPU_RUNTIME · PyTorch와 GPU 드라이버의 호환성을 확인하세요."
    } else {
        "생성·저장 검증 실패 · ComfyUI 이력과 PNG 출력을 확인하세요."
    }
}

#[cfg(test)]
mod low_memory;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trial_requires_current_diagnostics_and_never_starts_implicitly() {
        let root = tempfile::tempdir().unwrap();
        let app = Engine::open(root.path()).unwrap();
        for (width, height, edit) in [(512, 512, false), (511, 512, true), (512, 1552, false)] {
            assert!(app.generation_trial("stale", width, height, edit).is_err());
        }
        assert!(app.studio.projects().unwrap().is_empty());
        assert!(!root.path().join(HISTORY).exists());
        let data = STANDARD.decode(reference_png().unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&data).unwrap().width(), 768);
    }

    #[test]
    fn historic_trial_keeps_environment_and_never_stores_raw_errors() {
        let root = tempfile::tempdir().unwrap();
        let record = TrialRecord {
            fingerprint: "old".into(),
            low_memory: false,
            width: 512,
            height: 512,
            edit: true,
            at: 1,
            elapsed_ms: 25,
            success: false,
            detail: trial_error("GPU_OOM OOM_SAMPLE private").into(),
        };
        store(root.path(), &[record]).unwrap();
        let records = history(root.path()).unwrap();
        assert_eq!(records[0].fingerprint, "old");
        assert!(records[0].detail.contains("OOM_SAMPLE"));
        assert!(!records[0].detail.contains("private"));
        std::fs::write(root.path().join(HISTORY), "invalid").unwrap();
        assert!(history(root.path()).is_err());
    }

    #[test]
    #[ignore = "explicit opt-in only: submits three real jobs to local ComfyUI"]
    fn local_gpu_generation_trials() -> Result<()> {
        ensure!(
            std::env::var("GAMEART_GPU_TRIALS").as_deref() == Ok("1"),
            "set GAMEART_GPU_TRIALS=1 to submit"
        );
        let root = tempfile::tempdir()?;
        let engine = Engine::open(root.path())?;
        let mut report = engine.diagnose(engine.settings())?;
        for check in &report.checks {
            if check.status == "error" {
                eprintln!("{} · {}", check.name, check.detail);
            }
        }
        ensure!(
            report.ready && report.edit_ready,
            "ComfyUI 또는 모델 미준비"
        );
        let server = report.server.as_ref().context("서버 없음")?;
        let primary = server.devices.first().context("주 장치 없음")?;
        println!(
            "ComfyUI {} · {:?} · {}",
            server.version, server.pytorch_version, primary.name
        );
        ensure!(primary.kind == "cuda", "CUDA 장치 확인 필요");
        for (width, height, edit) in [(512, 512, false), (832, 1216, false), (768, 512, true)] {
            report = engine.generation_trial(&report.fingerprint, width, height, edit)?;
            let record = &report.trials[0];
            println!(
                "{width}×{height} edit={edit} {} ms · {}",
                record.elapsed_ms, record.detail
            );
            ensure!(
                record.success && record.fingerprint == report.fingerprint,
                "시험 생성 또는 환경 일치 확인 실패"
            );
        }
        ensure!(
            report.trials.len() == 3 && engine.studio.projects()?.is_empty(),
            "시험 격리 오류"
        );
        Ok(())
    }
}
