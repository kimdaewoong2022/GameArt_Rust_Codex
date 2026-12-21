//! Blocking I/O lives on the dedicated queue worker and Tauri blocking pool.
mod comfy;
mod diagnostics;
mod graph;
mod media;
mod planning;
mod reference;
#[cfg(test)]
mod regression;
pub use planning::{Brief, Plan};
mod weights;

use anyhow::{Context, Result, ensure};
use comfy::Local;
use diagnostics::Verified;
pub use diagnostics::{Diagnosis, Settings};
use gameart_studio::{Batch, Job, Output, Studio};
pub use graph::{edit_graph_hash, graph_hash};
pub use media::{Proof, export_png, image_data};
pub use reference::{import_reference, reference_image};
use std::{
    fs::{self, File},
    io::Write,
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
        let path = base.join("settings.json");
        local_path(&path)?;
        let settings = if path.try_exists()? {
            serde_json::from_reader(File::open(path)?)?
        } else {
            Settings::default()
        };
        Ok(Self {
            studio,
            base: base.to_owned(),
            verified: Mutex::new(Verified {
                settings,
                ..Default::default()
            }),
            inspection: Mutex::new(()),
        })
    }

    pub fn settings(&self) -> Settings {
        self.verified.lock().unwrap().settings.clone()
    }

    pub fn diagnose(&self, settings: Settings) -> Result<Diagnosis> {
        let _serial = self.inspection.lock().unwrap();
        let previous = {
            let mut state = self.verified.lock().unwrap();
            state.ready = false;
            state.edit_ready = false;
            state.clone()
        };
        let (report, current) = diagnostics::inspect(&self.base, settings, &previous)?;
        if previous.settings != report.settings {
            let mut file = tempfile::NamedTempFile::new_in(&self.base)?;
            file.write_all(&serde_json::to_vec_pretty(&report.settings)?)?;
            file.as_file().sync_all()?;
            file.persist(self.base.join("settings.json"))?;
        }
        *self.verified.lock().unwrap() = current;
        Ok(report)
    }

    pub fn enqueue(&self, pid: &str, batch: Batch) -> Result<()> {
        if batch.mode == "real" {
            let verified = self.verified.lock().unwrap();
            ensure!(
                verified.allowed(),
                "MODEL_MISSING · 모델과 로컬 서버를 진단한 뒤 다시 시도하세요."
            );
            ensure!(
                if batch.reference_id.is_some() {
                    verified.edit_ready
                } else {
                    verified.ready
                },
                "GRAPH_INCOMPATIBLE · 선택한 생성 방식의 환경 점검 결과를 확인하세요."
            );
            diagnostics::space(fs2::available_space(&self.base)?)?;
        }
        if let Some(rid) = &batch.reference_id {
            reference::checked(&self.studio, pid, rid)?;
        }
        self.studio.enqueue_batch(pid, batch)?;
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
        let ready = verified.allowed();
        let _gpu = if ready {
            let Some(lock) = self.gpu_lock()? else {
                return Ok(false);
            };
            Some(lock)
        } else {
            None
        };
        let (job, existing) = if let Some((job, prompt_id, port)) = self.studio.recoverable(pid)? {
            if !ready || port != verified.settings.comfy_port {
                return Ok(false);
            }
            self.studio.resume(pid, &job.id)?;
            (job, Some(prompt_id))
        } else if let Some(job) = self.studio.claim_next(pid, ready)? {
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

    fn run_real(
        &self,
        pid: &str,
        job: &Job,
        verified: &Verified,
        existing: Option<String>,
        unknown: &mut bool,
    ) -> Result<()> {
        let start = Instant::now();
        let jid = &job.id;
        let port = verified.settings.comfy_port;
        let client = Local::new(port)?;
        let edit = job.reference_id.is_some();
        let version = client.preflight(edit)?;
        let prompt_id = if let Some(id) = existing {
            id
        } else {
            diagnostics::space(fs2::available_space(&self.base)?)?;
            ensure!(
                verified.allowed(),
                "MODEL_MISSING · 모델이 변경되었습니다. 다시 진단하세요."
            );
            let reference = job
                .reference_id
                .as_deref()
                .map(|rid| reference::checked(&self.studio, pid, rid).map(|(_, bytes)| bytes))
                .transpose()?;
            let id = client.submit(job, reference, unknown)?;
            self.studio.submitted(pid, jid, &id, port)?;
            id
        };
        let name = client.monitor(job, &prompt_id, unknown, || {
            Ok(self.studio.running(pid, jid)?)
        })?;
        self.studio.saving(pid, jid)?;
        diagnostics::space(fs2::available_space(&self.base)?)?;
        let bytes = client.download(&name)?;
        let sha256 = media::save(&self.studio, pid, job, &bytes).context("이미지 저장 실패")?;
        let output = Output {
            width: job.width,
            height: job.height,
            sha256,
            model_hash: WEIGHTS[0].sha.into(),
            graph_hash: if edit {
                edit_graph_hash()
            } else {
                graph_hash()
            },
            server_version: version,
            elapsed_ms: start.elapsed().as_millis() as u64,
        };
        self.studio.succeed(pid, jid, output)?;
        Ok(())
    }
}
