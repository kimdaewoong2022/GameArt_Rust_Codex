use crate::{
    comfy::Local,
    graph,
    weights::{Signature, WEIGHTS, default_dir, local_path},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub model_dir: String,
    pub comfy_port: u16,
    pub lm_port: u16,
    /// Only explicitly dedicated instances accept scoped running-job interrupts.
    #[serde(default)]
    pub dedicated_comfy: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model_dir: String::new(),
            comfy_port: 8188,
            lm_port: 1234,
            dedicated_comfy: false,
        }
    }
}

impl Settings {
    pub fn dir(&self) -> Result<PathBuf> {
        ensure!(
            self.comfy_port > 0 && self.lm_port > 0 && self.comfy_port != self.lm_port,
            "서로 다른 1~65535 사이 포트를 지정하세요."
        );
        let dir = if self.model_dir.trim().is_empty() {
            default_dir()
        } else {
            PathBuf::from(self.model_dir.trim())
        };
        local_path(&dir)?;
        Ok(dir)
    }
}

#[derive(Serialize, Debug)]
pub struct Check {
    pub name: String,
    pub status: &'static str,
    pub detail: String,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    pub settings: Settings,
    pub checks: Vec<Check>,
    pub ready: bool,
    pub edit_ready: bool,
    pub status: &'static str,
}

#[derive(Clone, Default)]
pub(crate) struct Verified {
    pub settings: Settings,
    pub weights: [Option<Signature>; 3],
    pub ready: bool,
    pub edit_ready: bool,
}
impl Verified {
    pub fn allowed(&self) -> bool {
        (self.ready || self.edit_ready)
            && self
                .weights
                .iter()
                .zip(&WEIGHTS)
                .all(|(s, w)| s.as_ref().is_some_and(|s| s.unchanged(w)))
    }
}

pub(crate) fn space(available: u64) -> Result<()> {
    ensure!(
        available >= 256 * 1024 * 1024,
        "STORAGE_FULL · 256 MiB 이상의 여유 공간을 확보하세요."
    );
    Ok(())
}

fn capture(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command.args(args).output().ok()?;
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !value.is_empty()).then_some(value)
}

fn system_checks(checks: &mut Vec<Check>) {
    let mut tool = |name: &str, detail: Option<String>| {
        checks.push(Check {
            name: name.into(),
            status: if detail.is_some() { "ok" } else { "warning" },
            detail: detail
                .unwrap_or_else(|| "감지되지 않음 · 설치 상태 또는 PATH를 확인하세요.".into()),
        })
    };
    tool(
        "GPU · VRAM(MiB) · 드라이버",
        capture(
            "nvidia-smi",
            &[
                "--query-gpu=name,memory.total,driver_version",
                "--format=csv,noheader,nounits",
            ],
        ),
    );
    tool("Rust", capture("rustc", &["--version"]));
    tool("Node.js", capture("node", &["--version"]));
    #[cfg(windows)]
    {
        let pf = std::env::var_os("ProgramFiles(x86)")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:/Program Files (x86)"));
        tool(
            "MSVC 빌드 도구",
            capture(
                &pf.join("Microsoft Visual Studio/Installer/vswhere.exe")
                    .to_string_lossy(),
                &[
                    "-products",
                    "*",
                    "-latest",
                    "-requires",
                    "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                    "-property",
                    "installationVersion",
                ],
            ),
        );
        let webview = [Some(pf), dirs::data_local_dir()]
            .into_iter()
            .flatten()
            .find_map(|root| {
                fs::read_dir(root.join("Microsoft/EdgeWebView/Application"))
                    .ok()?
                    .flatten()
                    .find(|e| e.path().join("msedgewebview2.exe").is_file())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
            });
        tool("WebView2", webview);
    }
}

pub(crate) fn inspect(
    data: &Path,
    settings: Settings,
    previous: &Verified,
) -> Result<(Diagnosis, Verified)> {
    let dir = settings.dir()?;
    let mut checks = vec![];
    system_checks(&mut checks);
    let mut verified = Verified {
        settings: settings.clone(),
        ..Default::default()
    };
    let disk = (|| -> Result<String> {
        let available = fs2::available_space(data)?;
        space(available)?;
        let _test = tempfile::tempfile_in(data)?;
        Ok(format!(
            "여유 공간 {:.1} GiB · 임시 파일 쓰기 가능",
            available as f64 / 1_073_741_824.
        ))
    })();
    let disk_ok = disk.is_ok();
    checks.push(Check {
        name: "프로젝트 저장소".into(),
        status: if disk_ok { "ok" } else { "error" },
        detail: disk.unwrap_or_else(|e| e.to_string()),
    });
    let mut registered = true;
    for (i, w) in WEIGHTS.iter().enumerate() {
        let (status, detail) = match w.check(&dir, previous.weights[i].as_ref()) {
            Ok(sig) => {
                let installed = w.installed(&dir, &sig);
                registered &= installed;
                let text = format!(
                    "{} · SHA-256 {}{}",
                    sig.path.display(),
                    w.sha,
                    if installed {
                        ""
                    } else {
                        " · ComfyUI 모델 폴더에 등록하세요."
                    }
                );
                verified.weights[i] = Some(sig);
                (if installed { "ok" } else { "warning" }, text)
            }
            Err(e) => {
                registered = false;
                ("error", format!("{e:#}"))
            }
        };
        checks.push(Check {
            name: w.name.into(),
            status,
            detail,
        });
    }
    // Fetch the schema once. Missing editing nodes must not disable text jobs.
    let server = Local::new(settings.comfy_port)?.server_info();
    let mut compatibility = |name: &str, check: fn(&serde_json::Value, &str) -> Result<()>| {
        let result = match &server {
            Ok((version, nodes)) => check(nodes, version)
                .map(|()| format!("v{version} · 4B Distilled 그래프 호환"))
                .map_err(|e| format!("GRAPH_INCOMPATIBLE · {e}")),
            Err(e) => Err(format!("{e:#}")),
        };
        let ok = result.is_ok();
        checks.push(Check {
            name: format!("ComfyUI · {} · {name}", settings.comfy_port),
            status: if ok { "ok" } else { "error" },
            detail: result.unwrap_or_else(|e| e),
        });
        registered && disk_ok && ok
    };
    let ready = compatibility("텍스트 생성", graph::check_nodes);
    let edit_ready = compatibility("참조 이미지 편집", graph::check_edit_nodes);
    let lm = Local::new(settings.lm_port)?
        .read("/v1/models")
        .ok()
        .and_then(|v| {
            v["data"]
                .as_array()
                .map(|a| a.iter().filter(|m| m["id"].is_string()).count())
        })
        .unwrap_or(0);
    checks.push(Check {
        name: format!("LM Studio · {}", settings.lm_port),
        status: if lm > 0 { "ok" } else { "warning" },
        detail: if lm > 0 {
            format!("로컬 모델 {lm}개")
        } else {
            "연결된 모델 없음 · 수동 프롬프트 사용 가능".into()
        },
    });
    verified.ready = ready;
    verified.edit_ready = edit_ready;
    let status = if ready || edit_ready {
        "READY"
    } else if verified.weights[0].is_some() && !registered {
        "MODEL_ONLY"
    } else {
        "BLOCKED"
    };
    Ok((
        Diagnosis {
            settings,
            checks,
            ready,
            edit_ready,
            status,
        },
        verified,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_ports_paths_and_full_disk() {
        assert!(
            Settings {
                lm_port: 8188,
                ..Default::default()
            }
            .dir()
            .is_err()
        );
        assert!(
            Settings {
                comfy_port: 0,
                ..Default::default()
            }
            .dir()
            .is_err()
        );
        assert!(
            Settings {
                model_dir: "../x".into(),
                ..Default::default()
            }
            .dir()
            .is_err()
        );
        assert!(space(0).unwrap_err().to_string().contains("STORAGE_FULL"));
        assert!(space(1 << 30).is_ok());
    }
}
