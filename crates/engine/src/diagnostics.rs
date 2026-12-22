use crate::{
    comfy::Local,
    graph,
    hardware::{Hardware, Server, capture},
    weights::{Signature, WEIGHTS, default_dir, hash, local_path},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ServerBackend {
    #[default]
    Cuda,
    Cpu,
    Xpu,
}
impl ServerBackend {
    fn name(self) -> &'static str {
        match self {
            Self::Cuda => "cuda",
            Self::Cpu => "cpu",
            Self::Xpu => "xpu",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub model_dir: String,
    pub comfy_port: u16,
    pub lm_port: u16,
    /// Only explicitly dedicated instances accept scoped running-job interrupts.
    #[serde(default)]
    pub dedicated_comfy: bool,
    #[serde(default)]
    pub low_memory: bool,
    #[serde(default)]
    pub server_backend: ServerBackend,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model_dir: String::new(),
            comfy_port: 8188,
            lm_port: 1234,
            dedicated_comfy: false,
            low_memory: false,
            server_backend: ServerBackend::default(),
        }
    }
}

impl Settings {
    pub(crate) fn check_backend(&self, server: &Server) -> Result<()> {
        ensure!(
            !self.dedicated_comfy || self.server_backend.name() == server.backend,
            "GPU_RUNTIME · 전용 서버 설정({})과 실행 중인 장치({})가 다릅니다. 해당 포트와 시작 옵션을 확인하세요. 기존 서버는 공유 설정으로 연결할 수 있습니다.",
            self.server_backend.name(),
            server.backend
        );
        Ok(())
    }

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
    pub hardware: Hardware,
    pub server: Option<Server>,
    pub fingerprint: String,
    #[serde(default)]
    pub trials: Vec<crate::TrialRecord>,
    pub ready: bool,
    pub edit_ready: bool,
    pub low_memory_edit_ready: bool,
    pub status: &'static str,
}

#[derive(Clone, Default)]
pub(crate) struct Verified {
    pub settings: Settings,
    pub recovery_required: bool,
    pub weights: [Option<Signature>; 3],
    pub fingerprint: String,
    pub ready: bool,
    pub edit_ready: bool,
    pub low_memory_edit_ready: bool,
}
impl Verified {
    pub fn supports(&self, edit: bool, low_memory: bool) -> bool {
        match (edit, low_memory) {
            (false, _) => self.ready,
            (true, false) => self.edit_ready,
            (true, true) => self.low_memory_edit_ready,
        }
    }

    pub fn allowed(&self) -> bool {
        !self.recovery_required
            && (self.ready || self.edit_ready || self.low_memory_edit_ready)
            && self
                .weights
                .iter()
                .zip(WEIGHTS.iter())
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

// Only stable evidence belongs in the trial key. Free RAM, VRAM and disk
// space vary even between the two checks that bracket a single generation.
fn fingerprint(verified: &Verified, host: &Hardware, server: Option<&Server>) -> Result<String> {
    let adapters: Vec<_> = host
        .gpus
        .iter()
        .map(|g| (g.index, &g.name, &g.driver, g.vram_total))
        .collect();
    let backend = server.map(|s| {
        let devices: Vec<_> = s
            .devices
            .iter()
            .map(|d| (&d.kind, d.index, &d.name, d.vram_total))
            .collect();
        (
            &s.version,
            &s.pytorch_version,
            &s.backend,
            &s.memory_flags,
            s.cuda_device,
            devices,
        )
    });
    let models: Vec<_> = WEIGHTS
        .iter()
        .zip(&verified.weights)
        .map(|(w, sig)| (w.sha, sig.as_ref().map(|s| s.path.to_string_lossy())))
        .collect();
    Ok(hash(&serde_json::to_vec(&(
        &host.os,
        &host.arch,
        host.ram_total,
        adapters,
        backend,
        &verified.settings,
        models,
        graph::graph_hash(),
        graph::edit_graph_hash(),
        graph::low_memory_edit_graph_hash(),
        verified.ready,
        verified.edit_ready,
        verified.low_memory_edit_ready,
    ))?))
}

fn system_checks(checks: &mut Vec<Check>, host: &Hardware) {
    let old_driver = host.gpus.iter().filter(|g| g.index.is_some()).any(|g| {
        g.driver
            .as_deref()
            .and_then(|d| d.split('.').next()?.parse::<u32>().ok())
            .is_some_and(|branch| branch < 580)
    });
    let (status, detail) = if !host.nvidia_smi {
        (
            "warning",
            "nvidia-smi 탐지 불가 · CUDA를 사용할 때는 NVIDIA 드라이버와 PATH를 확인하세요. CPU·Intel XPU 등에서는 이 도구가 필요하지 않습니다.",
        )
    } else if old_driver {
        (
            "warning",
            "전용 CUDA 13.x의 일반 드라이버 기준은 580 계열 이상입니다. 드라이버와 PyTorch 실행 상태를 확인하세요.",
        )
    } else {
        (
            "ok",
            "nvidia-smi 응답 확인 · 서버에서 사용 중인 장치와 실제 생성 결과는 별도로 확인하세요.",
        )
    };
    checks.push(Check {
        name: "로컬 NVIDIA 드라이버".into(),
        status,
        detail: detail.into(),
    });
    let mut tool = |name: &str, detail: Option<String>| {
        checks.push(Check {
            name: name.into(),
            status: if detail.is_some() { "ok" } else { "warning" },
            detail: detail
                .unwrap_or_else(|| "감지되지 않음 · 설치 상태 또는 PATH를 확인하세요.".into()),
        })
    };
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
    let hardware = Hardware::detect();
    system_checks(&mut checks, &hardware);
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
        let (status, detail) = match w.check(
            &dir,
            previous.weights[i].as_ref(),
            settings.model_dir.trim().is_empty(),
        ) {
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
                ("error", format!("{e:#} · 수동 다운로드 {}", w.url))
            }
        };
        checks.push(Check {
            name: w.name.into(),
            status,
            detail,
        });
    }
    // Fetch the schema once. Missing editing nodes must not disable text jobs.
    let comfy = Local::new(settings.comfy_port)?;
    // Keep the available device data even if the node list is unavailable.
    let stats = comfy.system_stats();
    let schema = match &stats {
        Ok(server) => settings
            .check_backend(server)
            .and_then(|()| comfy.nodes())
            .map(|nodes| (&server.version, nodes))
            .map_err(|e| format!("{e:#}")),
        Err(e) => Err(format!("{e:#}")),
    };
    let mut compatibility = |name: &str, check: fn(&serde_json::Value, &str) -> Result<()>| {
        let result = match &schema {
            Ok((version, nodes)) => check(nodes, version)
                .map(|()| format!("v{version} · 4B Distilled 그래프 호환"))
                .map_err(|e| format!("GRAPH_INCOMPATIBLE · {e}")),
            Err(e) => Err(e.clone()),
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
    let low_memory_edit_ready = compatibility(
        "저메모리 참조 편집 · 0.5MP",
        graph::check_low_memory_edit_nodes,
    );
    let server = stats.ok();
    if let Some(stats) = &server {
        if stats.backend != "cuda" {
            checks.push(Check {
                name: "ComfyUI 주 장치".into(),
                status: "warning",
                detail: match stats.backend.as_str() {
                    "cpu" => "서버가 CPU를 사용합니다. GPU 추론이 필요하면 서버의 장치 설정을 확인하세요.",
                    "unknown" => "장치 탐지 불가 · 서버의 /system_stats 응답을 확인하세요.",
                    _ => "이 장치의 생성 성능은 미검증입니다. 작은 시험 생성으로 먼저 확인하세요.",
                }.into(),
            });
        }
        if ready || edit_ready || low_memory_edit_ready {
            let mode = if settings.dedicated_comfy {
                "전용으로 지정한 서버"
            } else {
                "기존 서버"
            };
            checks.push(Check {
                name: format!("모델 확인 범위 · {mode}"),
                status: "ok",
                detail: "로컬 파일 SHA-256과 서버 모델 목록의 파일명이 맞습니다. 서버가 실제로 읽은 파일의 경로와 해시는 확인할 수 없습니다. 동명 파일의 검색 순서를 확인하세요.".into(),
            });
        }
    }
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
    verified.low_memory_edit_ready = low_memory_edit_ready;
    verified.fingerprint = fingerprint(&verified, &hardware, server.as_ref())?;
    let status = if ready || edit_ready || low_memory_edit_ready {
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
            hardware,
            server,
            fingerprint: verified.fingerprint.clone(),
            trials: Vec::new(),
            ready,
            edit_ready,
            low_memory_edit_ready,
            status,
        },
        verified,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{Drive, Gpu};
    use serde_json::json;

    #[test]
    fn previous_settings_stay_standard_and_shared_servers_keep_their_device() {
        let mut settings: Settings = serde_json::from_value(json!({
            "modelDir":"", "comfyPort":8188, "lmPort":1234
        }))
        .unwrap();
        assert_eq!(settings, Settings::default());
        let stats = Server::parse(&json!({
            "system":{"comfyui_version":"0.49.0"}, "devices":[{"type":"xpu","name":"Arc"}]
        }))
        .unwrap();
        settings.check_backend(&stats).unwrap();
        settings.dedicated_comfy = true;
        assert!(settings.check_backend(&stats).is_err());
        settings.server_backend = ServerBackend::Xpu;
        settings.check_backend(&stats).unwrap();
        settings.low_memory = true;
        let next = serde_json::to_value(&settings).unwrap();
        assert_eq!(next["serverBackend"], "xpu");
        assert_eq!(next["lowMemory"], true);
    }

    #[test]
    fn trial_key_depends_on_configuration_and_not_free_memory_or_disk_space() {
        let mut host = Hardware {
            os: "Windows".into(),
            arch: "x64".into(),
            ram_total: Some(32 << 30),
            ram_free: None,
            nvidia_smi: true,
            gpus: vec![Gpu {
                index: Some(0),
                name: "GPU A".into(),
                driver: Some("621.47".into()),
                vram_total: Some(16 << 30),
                vram_free: None,
            }],
            drives: vec![],
        };
        let mut stats = Server::parse(&json!({
            "system":{"comfyui_version":"0.49.0","pytorch_version":"2.14.1+cu130"},
            "devices":[{"type":"cuda","index":0,"name":"GPU A"}]
        }))
        .unwrap();
        let mut verified = Verified::default();
        let baseline = fingerprint(&verified, &host, Some(&stats)).unwrap();
        host.ram_free = Some(21 << 30);
        host.drives.push(Drive {
            name: "C:\\".into(),
            total: None,
            free: Some(1 << 30),
        });
        host.gpus[0].vram_free = Some(10 << 30);
        stats.devices[0].vram_free = Some(12 << 30);
        stats.ram_free = Some(15 << 30);
        assert_eq!(
            baseline,
            fingerprint(&verified, &host, Some(&stats)).unwrap()
        );
        assert_ne!(baseline, fingerprint(&verified, &host, None).unwrap());
        stats.devices[0].name = "GPU B".into();
        assert_ne!(
            baseline,
            fingerprint(&verified, &host, Some(&stats)).unwrap()
        );
        stats.devices[0].name = "GPU A".into();
        stats.pytorch_version = None;
        assert_ne!(
            baseline,
            fingerprint(&verified, &host, Some(&stats)).unwrap()
        );
        stats.pytorch_version = Some("2.14.1+cu130".into());
        host.gpus[0].driver = Some("579.99".into());
        assert_ne!(
            baseline,
            fingerprint(&verified, &host, Some(&stats)).unwrap()
        );
        host.gpus[0].driver = Some("621.47".into());
        verified.settings.comfy_port = 8288;
        assert_ne!(
            baseline,
            fingerprint(&verified, &host, Some(&stats)).unwrap()
        );
    }

    #[test]
    fn wrong_port_wrong_version_and_missing_nodes_are_distinct() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let client = Local::new(listener.local_addr().unwrap().port()).unwrap();
        let server = thread::spawn(move || {
            for response in [
                "<html>local server</html>",
                r#"{"system":{"comfyui_version":"0.49.0"}}"#,
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut headers = BufReader::new(&stream).lines();
                assert!(
                    headers
                        .next()
                        .unwrap()
                        .unwrap()
                        .starts_with("GET /system_stats ")
                );
                assert!(headers.any(|line| line.unwrap().is_empty()));
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}",
                    response.len()
                )
                .unwrap();
            }
        });
        assert!(
            client
                .system_stats()
                .unwrap_err()
                .to_string()
                .contains("PORT_CONFLICT")
        );
        let version = client.system_stats().unwrap().version;
        server.join().unwrap();
        assert!(
            client
                .system_stats()
                .unwrap_err()
                .to_string()
                .contains("SERVER_OFFLINE")
        );
        for check in [graph::check_nodes, graph::check_edit_nodes] {
            assert!(
                check(&json!({}), "0.48.0")
                    .unwrap_err()
                    .to_string()
                    .contains("VERSION_MISMATCH")
            );
            assert!(
                check(&json!({}), &version)
                    .unwrap_err()
                    .to_string()
                    .contains("NODE_MISSING")
            );
        }
    }

    #[test]
    fn submission_and_reconnect_require_the_specific_profile() {
        let mut verified = Verified {
            ready: true,
            edit_ready: true,
            ..Verified::default()
        };
        assert!(verified.supports(false, true));
        assert!(verified.supports(true, false));
        assert!(!verified.supports(true, true));
        verified.ready = false;
        verified.edit_ready = false;
        verified.low_memory_edit_ready = true;
        assert!(!verified.supports(false, true));
        assert!(!verified.supports(true, false));
        assert!(verified.supports(true, true));
    }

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
