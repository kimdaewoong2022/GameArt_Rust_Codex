//! Short-lived local LM Studio instance. No remote model, user-supplied CLI
//! arguments or changes to the user's existing LM Studio instances.
use crate::{Settings, comfy::Local, hardware::capture};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) const OPTION: &str = "gameart-gpu-qwen3-4b";
pub(super) const INSTANCE_PREFIX: &str = "gameart-ideas-session-";
const MODEL: &str = "qwen3-4b-instruct-2507";
// lms load --estimate-only reports 2.69 GiB for Q4_K_M at 4096 tokens.
const MIN_MIB: u64 = 3584;

fn installation(settings: &Settings) -> Option<PathBuf> {
    if !cfg!(windows) || settings.lm_port != 1234 {
        return None;
    }
    let root = dirs::home_dir()?.join(".lmstudio");
    let cli = root.join("bin/lms.exe");
    let file = root.join(
        "models/lmstudio-community/Qwen3-4B-Instruct-2507-GGUF/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    );
    (cli.is_file() && file.metadata().ok()?.len() == 2_497_280_448).then_some(cli)
}

fn memory() -> Option<(u64, u64)> {
    let output = capture(
        "nvidia-smi",
        &[
            "--query-gpu=memory.total,memory.free",
            "--format=csv,noheader,nounits",
        ],
    )?;
    // The CLI controls placement. Do not assume which adapter it will pick.
    let mut cards = output.lines();
    let (total, free) = cards.next()?.split_once(',')?;
    if cards.next().is_some() {
        return None;
    }
    Some((total.trim().parse().ok()?, free.trim().parse().ok()?))
}

fn matches_model(list: &Value, instance: Option<&str>) -> bool {
    list["models"].as_array().is_some_and(|models| {
        models.iter().any(|m| {
            m["type"] == "llm"
                && m["key"] == MODEL
                && m["quantization"]["name"] == "Q4_K_M"
                && instance.is_none_or(|id| {
                    m["loaded_instances"]
                        .as_array()
                        .is_some_and(|entries| entries.iter().any(|entry| entry["id"] == id))
                })
        })
    })
}

pub(super) fn supported(settings: &Settings) -> bool {
    installation(settings).is_some()
        && memory().is_some_and(|(total, _)| total >= MIN_MIB)
        && Local::new(settings.lm_port)
            .and_then(|lm| lm.read("/api/v1/models"))
            .is_ok_and(|models| matches_model(&models, None))
}

fn needs_release((total, free): (u64, u64), clear_idle_cache: bool) -> Result<bool> {
    ensure!(
        total >= MIN_MIB,
        "GPU 메모리가 부족합니다. 일반 모델을 선택하세요."
    );
    if free >= MIN_MIB {
        return Ok(false);
    }
    ensure!(
        clear_idle_cache,
        "GPU 여유 메모리가 {free} MiB입니다. 3.5 GiB 이상 확보하거나 유휴 ComfyUI 캐시 해제를 선택하세요."
    );
    Ok(true)
}

fn prepare_memory(settings: &Settings, clear_idle_cache: bool) -> Result<()> {
    if !needs_release(
        memory().context("NVIDIA GPU의 여유 메모리를 확인할 수 없습니다.")?,
        clear_idle_cache,
    )? {
        return Ok(());
    }
    Local::new(settings.comfy_port)?.free_idle_models()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(250));
        if memory().is_some_and(|(_, free)| free >= MIN_MIB) {
            return Ok(());
        }
    }
    bail!("GPU 여유 메모리가 여전히 부족합니다. 일반 모델을 선택하세요.")
}

pub(super) struct Lease<'a> {
    client: &'a Local,
    pub(super) id: String,
}

impl<'a> Lease<'a> {
    pub(super) fn load(
        client: &'a Local,
        settings: &Settings,
        clear_idle_cache: bool,
    ) -> Result<Self> {
        let cli = installation(settings)
            .context("기본 경로의 LM Studio CLI와 Qwen3 4B 모델, 포트 1234를 확인하세요.")?;
        ensure!(
            matches_model(&client.read("/api/v1/models")?, None),
            "로컬 Qwen3 4B Q4_K_M 모델을 확인하세요."
        );
        prepare_memory(settings, clear_idle_cache)?;
        let id = format!("{INSTANCE_PREFIX}{}", Uuid::new_v4());
        let mut command = Command::new(cli);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .args([
                "load",
                MODEL,
                "--gpu",
                "max",
                "-c",
                "4096",
                "--parallel",
                "1",
                "--identifier",
                &id,
                "--ttl",
                "60",
                "--yes",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("LM Studio CLI를 실행하지 못했습니다.")?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                ensure!(
                    status.success(),
                    "GPU 모델을 불러오지 못했습니다. LM Studio와 GPU 메모리를 확인하세요."
                );
                break;
            }
            if start.elapsed() >= Duration::from_secs(45) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("GPU 모델 로딩 시간이 초과되었습니다. 일반 모델을 선택해 보세요.");
            }
            thread::sleep(Duration::from_millis(50));
        }
        let lease = Self { client, id };
        ensure!(
            matches_model(&client.read("/api/v1/models")?, Some(&lease.id)),
            "LM Studio에서 이번 요청의 Qwen 모델을 확인하지 못했습니다."
        );
        Ok(lease)
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        // A short idle TTL is the fallback for server errors or app exit.
        let _ = self.client.release_idea_model(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_reclaim_if_needed_and_authorized() {
        assert!(needs_release((16384, 1500), false).is_err());
        assert!(needs_release((16384, 1500), true).unwrap());
        assert!(!needs_release((16384, MIN_MIB), true).unwrap());
        assert!(!needs_release((16384, 8192), false).unwrap());
        assert!(needs_release((2048, 1800), true).is_err());
    }

    #[test]
    fn require_our_own_instance_of_the_planning_model() {
        let mut list = json!({"models":[
            {"type":"llm","key":MODEL,"quantization":{"name":"Q4_K_M"},
                "loaded_instances":[{"id":"gameart-planner"}]},
            {"type":"llm","key":"other","loaded_instances":[{"id":"requested"}]}
        ]});
        assert!(matches_model(&list, None));
        assert!(!matches_model(&list, Some("requested")));
        list["models"][0]["loaded_instances"][0]["id"] = json!("requested");
        assert!(matches_model(&list, Some("requested")));
        list["models"][0]["quantization"]["name"] = json!("Q8_0");
        assert!(!matches_model(&list, Some("requested")));
    }
}
