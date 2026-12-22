//! Blocking I/O lives on the dedicated queue worker and Tauri blocking pool.
pub mod automatic;
mod comfy;
mod delivery;
pub use delivery::{Delivery, Item, deliver};
mod diagnostics;
mod graph;
pub mod hardware;
mod ideas;
pub mod identity;
pub use ideas::{IdeaField, IdeaRequest, PromptIdea};
mod media;
mod palette;
mod planning;
mod reference;
mod settings_store;
pub mod swatches;
mod trials;
mod wardrobe;
pub use trials::TrialRecord;
#[cfg(test)]
mod regression;
pub use planning::{Brief, Plan};
mod weights;

use anyhow::{Context, Result, ensure};
use comfy::{Local, Run};
use diagnostics::Verified;
pub use diagnostics::{Diagnosis, ServerBackend, Settings};
use gameart_studio::{Batch, Job, Output, Studio};
pub use graph::{
    edit_graph_hash, graph_hash, graph_hash_for_job, low_memory_edit_graph_hash, swatch_upload_id,
};
pub use media::{Proof, export_png, image_data};
pub use palette::apply_project_palette;
pub use reference::{import_reference, reference_image};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use weights::{WEIGHTS, local_path};

pub struct Engine {
    pub studio: Studio,
    base: PathBuf,
    verified: Mutex<Verified>,
    inspection: Mutex<()>,
}

impl Engine {
    pub fn open(base: &Path) -> Result<Self> {
        local_path(base)?;
        fs::create_dir_all(base)?;
        let studio = Studio::open(&base.join("projects"))?;
        let loaded = settings_store::load(base);
        let recovery_required = loaded.is_err();
        let settings = loaded.unwrap_or_default();
        Ok(Self {
            studio,
            base: base.to_owned(),
            verified: Mutex::new(Verified {
                settings,
                recovery_required,
                ..Default::default()
            }),
            inspection: Mutex::new(()),
        })
    }

    pub fn settings(&self) -> Settings {
        self.verified.lock().unwrap().settings.clone()
    }

    fn connection_settings(&self) -> Result<Settings> {
        let current = self.verified.lock().unwrap();
        ensure!(
            !current.recovery_required,
            "SETTINGS_INVALID · 환경 점검에서 연결 설정을 복구하세요."
        );
        Ok(current.settings.clone())
    }

    pub fn diagnose(&self, settings: Settings) -> Result<Diagnosis> {
        self.inspect_settings(settings, false)
    }

    /// A user who explicitly saves the defaults has opted into shared-server
    /// mode. An automatic startup check must not make that choice for them.
    pub fn inspect_settings(&self, settings: Settings, save_defaults: bool) -> Result<Diagnosis> {
        let _serial = self.inspection.lock().unwrap();
        let previous = {
            let mut state = self.verified.lock().unwrap();
            state.ready = false;
            state.edit_ready = false;
            state.low_memory_edit_ready = false;
            state.clone()
        };
        if previous.recovery_required && !save_defaults {
            let mut report = settings_store::recovery_report(previous.settings);
            self.attach_history(&mut report);
            return Ok(report);
        }
        let (mut report, current) = diagnostics::inspect(&self.base, settings, &previous)?;
        self.attach_history(&mut report);
        let should_write = previous.recovery_required
            || previous.settings != report.settings
            || (save_defaults && !self.base.join("settings.json").try_exists()?);
        if should_write
            && let Some(backup) =
                settings_store::save(&self.base, &report.settings, previous.recovery_required)?
        {
            report.checks.push(diagnostics::Check {
                name: "설정 복구 완료".into(),
                status: "ok",
                detail: format!("기존 설정을 앱 데이터 폴더의 {backup} 파일에 보관했습니다."),
            });
        }
        *self.verified.lock().unwrap() = current;
        Ok(report)
    }

    pub fn enqueue(&self, pid: &str, mut batch: Batch) -> Result<()> {
        // A revision inherits its reference even when the caller omits it.
        if batch.reference_id.is_none()
            && let Some(jid) = batch.revision_of.as_deref()
        {
            batch.reference_id = self.studio.job(pid, jid)?.reference_id;
        }
        let style = if batch.project_style {
            Some(self.studio.style_at(pid, batch.version)?)
        } else {
            None
        };
        self.check_submission(
            pid,
            &batch.mode,
            batch
                .reference_id
                .as_deref()
                .into_iter()
                .chain(style.iter().flat_map(|s| s.style_reference_ids())),
            batch.low_memory,
        )?;
        self.studio.enqueue_batch(pid, batch)?;
        Ok(())
    }

    /// The caller must approve the exact smaller dimensions. The original attempt stays failed.
    pub fn reduced_job(&self, pid: &str, jid: &str, width: u32, height: u32) -> Result<Job> {
        let job = self.studio.job(pid, jid)?;
        self.check_submission(pid, &job.mode, job.reference_ids(), job.low_memory)?;
        Ok(self.studio.reduced_job(pid, jid, width, height)?)
    }

    pub fn enqueue_character_set(
        &self,
        pid: &str,
        rid: &str,
        version: u32,
        seed: u64,
    ) -> Result<()> {
        self.enqueue_character_set_with_memory(pid, rid, version, seed, self.settings().low_memory)
    }

    pub fn enqueue_character_set_with_memory(
        &self,
        pid: &str,
        rid: &str,
        version: u32,
        seed: u64,
        low_memory: bool,
    ) -> Result<()> {
        let style = self.studio.style_at(pid, version)?;
        self.check_submission(
            pid,
            "real",
            std::iter::once(rid).chain(style.style_reference_ids()),
            low_memory,
        )?;
        let batches =
            automatic::plan_with_memory(&self.studio, pid, rid, version, seed, low_memory)?;
        self.studio.enqueue_character_set(pid, batches)?;
        Ok(())
    }

    fn check_submission<'a>(
        &self,
        pid: &str,
        mode: &str,
        references: impl Iterator<Item = &'a str>,
        low_memory: bool,
    ) -> Result<()> {
        let mut references = references.peekable();
        if mode == "real" {
            let verified = self.verified.lock().unwrap();
            ensure!(
                verified.allowed(),
                "MODEL_MISSING · 모델과 로컬 서버를 진단한 뒤 다시 시도하세요."
            );
            ensure!(
                verified.supports(references.peek().is_some(), low_memory),
                "GRAPH_INCOMPATIBLE · 선택한 생성 방식의 환경 점검 결과를 확인하세요."
            );
            diagnostics::space(fs2::available_space(&self.base)?)?;
        }
        let mut seen = std::collections::HashSet::new();
        for rid in references {
            if seen.insert(rid) {
                reference::checked(&self.studio, pid, rid)?;
            }
        }
        Ok(())
    }

    // Separate app data directories still share the same per-user GPU lock.
    fn gpu_lock(&self) -> Result<Option<File>> {
        let root = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
        let path = root.join("gameart-studio.gpu.lock");
        local_path(&path)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    /// One call handles at most one attempt. Database transactions never span HTTP or decoding.
    pub fn tick(&self, pid: &str) -> Result<bool> {
        let verified = self.verified.lock().unwrap().clone();
        let _gpu = if verified.allowed() {
            self.gpu_lock()?
        } else {
            None
        };
        let ready = _gpu.is_some();
        if ready && let Some(j) = self.studio.pending_check(pid)? {
            if let Some(edit) = &j.identity {
                // Score the actual saved pixels, including any local protection.
                // Unlike six-view checks, this never silently changes the seed.
                match self.check_identity(pid, &j, edit) {
                    Ok(result) => self.studio.record_identity_check(
                        pid,
                        &j.id,
                        result.issue.as_deref(),
                        result.score,
                        Some(result.located),
                    )?,
                    Err(_) => self.studio.record_identity_check(
                        pid,
                        &j.id,
                        Some("기준본 또는 결과의 얼굴 비교 실패"),
                        0,
                        None,
                    )?,
                }
            } else {
                let check = automatic::assess(&self.studio, pid, &j);
                self.studio
                    .record_check(pid, &j.id, check.map_err(|_| ()))?;
            }
            return Ok(true);
        }
        let (job, existing) = if let Some((job, prompt_id, port)) = self.studio.recoverable(pid)? {
            // Leave the attempt recoverable until the original graph is available.
            if !ready
                || port != verified.settings.comfy_port
                || !verified.supports(graph::uses_images(&job), job.low_memory)
            {
                return Ok(false);
            }
            self.studio.resume(pid, &job.id)?;
            (job, Some(prompt_id))
        } else if let Some(job) = self.studio.claim_with_profiles(
            pid,
            ready && verified.ready,
            ready && verified.edit_ready,
            ready && verified.low_memory_edit_ready,
        )? {
            (job, None)
        } else {
            return Ok(false);
        };
        if job.mode == "simulation" {
            thread::sleep(Duration::from_millis(350));
            self.studio.simulated(pid, &job.id)?;
            return Ok(true);
        }
        let mut unknown = existing.is_some();
        if let Err(e) = self.run_real(pid, &job, &verified, existing, &mut unknown) {
            let msg = format!("{e:#}");
            if unknown
                || [
                    "GPU_OOM",
                    "RAM_OOM",
                    "GPU_RUNTIME",
                    "PORT_CONFLICT",
                    "VERSION_MISMATCH",
                    "NODE_MISSING",
                    "STORAGE_FULL",
                    "SERVER_OFFLINE",
                    "GRAPH_INCOMPATIBLE",
                    "MODEL_MISSING",
                ]
                .iter()
                .any(|s| msg.contains(s))
            {
                self.studio.pause_queue(pid, true)?;
            }
            self.studio.fail(pid, &job.id, &msg, unknown)?;
            return Err(e);
        }
        Ok(true)
    }

    fn check_identity(
        &self,
        pid: &str,
        job: &Job,
        edit: &gameart_studio::Identity,
    ) -> Result<identity::Comparison> {
        let (source, bytes) = reference::checked(&self.studio, pid, &edit.anchor_id)?;
        graph::validate_transform(job, source.width, source.height)?;
        let current = reference::normalize(&bytes)?;
        ensure!(
            current.dimensions() == (source.width, source.height),
            "기준본 크기 불일치"
        );
        let result = media::decode(&media::checked(&self.studio, pid, job)?, job)?.into_rgb8();
        // Inspect the face against the first approved character, even when
        // the visible full-body reference is a later garment or pose.
        let origin = self.studio.identity_origin(pid, &source.id)?;
        let mut check = if let Some((first, crop)) = &origin {
            let (_, png) = reference::checked(&self.studio, pid, &first.id)?;
            let original = reference::normalize(&png)?;
            ensure!(
                original.dimensions() == (first.width, first.height),
                "최초 기준본 크기 불일치"
            );
            identity::compare(&original, &result, *crop)?
        } else {
            identity::compare(&current, &result, edit.face)?
        };
        let issue = match edit.mode.as_str() {
            "outfit" if !identity::head_preserved(&current, &result, edit.face) => {
                Some("얼굴 보호 영역의 위치와 경계를 확인하세요.".to_owned())
            }
            "expression" => identity::expression_stats(&current, &result, edit.face)?.issue,
            "pose"
                if origin.is_some()
                    && wardrobe::color_change(&current, edit.face, &result, check.located) =>
            {
                Some("채택한 의상과 상의 또는 하의의 색상 차이를 확인하세요.".to_owned())
            }
            _ => None,
        };
        if let Some(issue) = issue {
            check.issue = Some(match check.issue {
                Some(face) => format!("{face} · {issue}"),
                None => issue,
            });
        }
        Ok(check)
    }

    fn run_real(
        &self,
        pid: &str,
        job: &Job,
        verified: &Verified,
        existing: Option<String>,
        unknown: &mut bool,
    ) -> Result<()> {
        let jid = &job.id;
        let port = verified.settings.comfy_port;
        let client = Local::new(port)?;
        let run = Run::new(
            &self.studio,
            pid,
            job,
            port,
            verified.settings.dedicated_comfy,
        );
        let resumed = Instant::now();
        if existing.is_none() && run.cancelling()? {
            return run.cancelled(false);
        }
        let version = client.preflight(job, &verified.settings)?;
        let (prompt_id, events) = if let Some(id) = existing {
            // A restarted worker never replaces an existing ComfyUI session or resends the prompt.
            run.time("reconnect", resumed.elapsed())?;
            (id, None)
        } else {
            diagnostics::space(fs2::available_space(&self.base)?)?;
            ensure!(
                verified.allowed(),
                "MODEL_MISSING · 모델이 변경되었습니다. 다시 진단하세요."
            );
            let reference = job
                .reference_id
                .as_deref()
                .map(|rid| -> Result<_> {
                    let (source, bytes) = reference::checked(&self.studio, pid, rid)?;
                    graph::validate_transform(job, source.width, source.height)?;
                    Ok(bytes)
                })
                .transpose()?;
            let events = run.connect();
            let Some(id) = client.submit(&run, reference, unknown)? else {
                return run.cancelled(false);
            };
            self.studio.submitted(pid, jid, &id, port)?;
            (id, events)
        };
        let Some(name) = client.monitor(&run, &prompt_id, unknown, events)? else {
            return Ok(());
        };
        // Saving and cancelling race for a single atomic transition.
        if let Err(e) = self.studio.saving(pid, jid) {
            if run.cancelling()? {
                return run.cancelled(true);
            }
            return Err(e.into());
        }
        diagnostics::space(fs2::available_space(&self.base)?)?;
        let transfer = Instant::now();
        let bytes = client.download(&name)?;
        run.time("download", transfer.elapsed())?;
        let save = Instant::now();
        let sha256 = media::save(&self.studio, pid, job, &bytes)
            .map_err(|err| {
                if err.chain().any(|cause| {
                    cause
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull)
                }) {
                    err.context("STORAGE_FULL · 공간 확보 후 저장을 재개하세요.")
                } else {
                    err
                }
            })
            .context("이미지 저장 실패")?;
        run.time("save", save.elapsed())?;
        let output = Output {
            width: job.width,
            height: job.height,
            sha256,
            model_hash: WEIGHTS[0].sha.into(),
            graph_hash: graph_hash_for_job(job),
            server_version: version,
            elapsed_ms: comfy::now_ms().saturating_sub(self.studio.attempt_started(pid, jid)?),
        };
        self.studio.succeed(pid, jid, output)?;
        Ok(())
    }
}
