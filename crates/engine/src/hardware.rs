//! Read-only host and ComfyUI telemetry. All capacities on the public API are bytes.
//! Missing tools or counters never prove that a device is absent or unusable.
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub os: String,
    pub arch: String,
    pub ram_total: Option<u64>,
    pub ram_free: Option<u64>,
    pub nvidia_smi: bool,
    pub gpus: Vec<Gpu>,
    pub drives: Vec<Drive>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    /// The nvidia-smi index is not necessarily PyTorch's visible device ordinal.
    pub index: Option<u32>,
    pub name: String,
    pub driver: Option<String>,
    pub vram_total: Option<u64>,
    pub vram_free: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Drive {
    pub name: String,
    pub total: Option<u64>,
    pub free: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub version: String,
    pub pytorch_version: Option<String>,
    /// CUDA is also used as the torch device type on ROCm builds.
    pub backend: String,
    pub memory_flags: Vec<&'static str>,
    pub ram_total: Option<u64>,
    pub ram_free: Option<u64>,
    pub cuda_device: Option<u32>,
    /// In the supported ComfyUI release the first entry is the primary torch device.
    pub devices: Vec<Device>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub name: String,
    pub kind: String,
    pub index: Option<u32>,
    pub vram_total: Option<u64>,
    pub vram_free: Option<u64>,
}

fn label(value: &Value) -> Option<String> {
    let s = value.as_str()?.trim();
    (!s.is_empty() && s.len() <= 256 && !s.contains(char::is_control)).then(|| s.to_owned())
}

fn entries(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten().take(64)
}

impl Server {
    /// Do not send the full system_stats response (in particular argv) to the UI.
    pub(crate) fn parse(stats: &Value) -> Result<Self> {
        let system = &stats["system"];
        let version = label(&system["comfyui_version"])
            .context("PORT_CONFLICT · 이 포트에서 ComfyUI 버전 정보를 찾을 수 없습니다.")?;
        let devices: Vec<_> = entries(&stats["devices"])
            .map(|d| {
                let kind = label(&d["type"]).unwrap_or_else(|| "unknown".into());
                // ComfyUI reports system memory in the VRAM fields for CPU and MPS.
                let shared = matches!(kind.as_str(), "cpu" | "mps");
                Device {
                    name: label(&d["name"]).unwrap_or_else(|| "장치명 미확인".into()),
                    kind,
                    index: d["index"].as_u64().and_then(|i| i.try_into().ok()),
                    vram_total: d["vram_total"].as_u64().filter(|_| !shared),
                    vram_free: d["vram_free"].as_u64().filter(|_| !shared),
                }
            })
            .collect();
        let pytorch_version = label(&system["pytorch_version"]);
        let primary = devices.first().map_or("unknown", |d| d.kind.as_str());
        let backend = match primary {
            "cuda"
                if pytorch_version
                    .as_deref()
                    .is_some_and(|v| v.to_ascii_lowercase().contains("rocm"))
                    || devices[0].name.to_ascii_lowercase().contains("radeon") =>
            {
                "rocm"
            }
            other => other,
        }
        .to_owned();
        let memory_flags = [
            "--lowvram",
            "--novram",
            "--cpu-vae",
            "--disable-dynamic-vram",
            "--enable-dynamic-vram",
            "--highvram",
            "--gpu-only",
            "--cpu",
            "--bf16-unet",
            "--fast-disk",
        ]
        .into_iter()
        .filter(|flag| {
            system["argv"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == flag))
        })
        .collect();
        let cuda_device = if primary == "cuda" {
            system["argv"].as_array().and_then(|args| {
                args.iter().enumerate().find_map(|(i, arg)| {
                    let arg = arg.as_str()?;
                    if arg == "--cuda-device" {
                        args.get(i + 1)?.as_str()?.parse().ok()
                    } else {
                        arg.strip_prefix("--cuda-device=")?.parse().ok()
                    }
                })
            })
        } else {
            None
        };
        Ok(Self {
            version,
            pytorch_version,
            backend,
            memory_flags,
            ram_total: system["ram_total"].as_u64(),
            ram_free: system["ram_free"].as_u64(),
            cuda_device,
            devices,
        })
    }
}

/// A broken driver or tool must not block the queue's diagnosis lock indefinitely.
pub(crate) fn capture(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        stdout.take(65537).read_to_end(&mut output).ok()?;
        (output.len() <= 65536).then_some(output)
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => return None,
            Ok(Some(_)) if reader.is_finished() => break,
            Ok(_) if started.elapsed() < Duration::from_secs(6) => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = reader.join().ok()??;
    let value = String::from_utf8_lossy(&output).trim().to_owned();
    (!value.is_empty()).then_some(value)
}

#[cfg(windows)]
fn windows_host() -> Option<Value> {
    // Constant script, no paths, model names or server strings interpolated.
    // Physical RAM is available even when a policy blocks CIM display queries.
    let ps = std::path::PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let script = r#"
        [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
        $ErrorActionPreference = 'SilentlyContinue'
        Add-Type -AssemblyName Microsoft.VisualBasic
        $mem = New-Object Microsoft.VisualBasic.Devices.ComputerInfo
        $os = Get-CimInstance Win32_OperatingSystem -Property Caption -OperationTimeoutSec 2
        $caption = if ($os.Caption) { $os.Caption } else { 'Windows' }
        $gpu = Get-CimInstance Win32_VideoController -Property Name,DriverVersion -OperationTimeoutSec 2
        @{
            os = "$caption $([Environment]::OSVersion.Version)"
            arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
            ramTotal = $mem.TotalPhysicalMemory
            ramFree = $mem.AvailablePhysicalMemory
            gpus = @($gpu | ForEach-Object { @{name=$_.Name;driver=$_.DriverVersion} })
            drives = @([IO.DriveInfo]::GetDrives() | Where-Object {
                $_.DriveType -eq 'Fixed' -and $_.IsReady
            } | ForEach-Object { @{name=$_.Name;free=$_.AvailableFreeSpace;total=$_.TotalSize} })
        } | ConvertTo-Json -Compress -Depth 4
    "#;
    let raw = capture(
        ps.to_str()?,
        &["-NoProfile", "-NonInteractive", "-Command", script],
    )?;
    serde_json::from_str(&raw).ok()
}

fn smi_gpu(line: &str) -> Option<Gpu> {
    // Split counters from the right so a device name can include a comma.
    let mut fields = line.rsplitn(4, ',').map(str::trim);
    let mib = |s: &str| s.parse::<u64>().ok()?.checked_mul(1024 * 1024);
    let vram_free = mib(fields.next()?);
    let vram_total = mib(fields.next()?);
    let driver = fields.next()?;
    let (index, name) = fields.next()?.split_once(',')?;
    let name = name.trim().trim_matches('"');
    if name.is_empty() {
        return None;
    }
    Some(Gpu {
        index: Some(index.trim().parse().ok()?),
        name: name.to_owned(),
        driver: driver
            .starts_with(|c: char| c.is_ascii_digit())
            .then(|| driver.into()),
        vram_total,
        vram_free,
    })
}

impl Hardware {
    /// Read local hardware counters without contacting a model server.
    pub fn detect() -> Self {
        #[cfg(windows)]
        let host = windows_host().unwrap_or_default();
        #[cfg(not(windows))]
        let host = Value::Null;
        let smi = capture(
            "nvidia-smi",
            &[
                "--query-gpu=index,name,driver_version,memory.total,memory.free",
                "--format=csv,noheader,nounits",
            ],
        );
        Self::parse(&host, smi.as_deref().unwrap_or_default())
    }

    fn parse(host: &Value, smi: &str) -> Self {
        let mut gpus: Vec<_> = smi.lines().filter_map(smi_gpu).collect();
        let nvidia_smi = !gpus.is_empty();
        // Keep WMI-only adapters (including integrated/virtual displays). Its
        // 32-bit AdapterRAM can wrap above 4 GiB, so do not use it as VRAM.
        for g in entries(&host["gpus"]) {
            if let Some(name) = label(&g["name"])
                && !gpus
                    .iter()
                    .any(|gpu| gpu.index.is_some() && gpu.name.eq_ignore_ascii_case(&name))
            {
                gpus.push(Gpu {
                    name,
                    index: None,
                    driver: label(&g["driver"]),
                    vram_total: None,
                    vram_free: None,
                });
            }
        }
        gpus.sort_by(|a, b| {
            (a.index.is_none(), a.index, &a.name, &a.driver).cmp(&(
                b.index.is_none(),
                b.index,
                &b.name,
                &b.driver,
            ))
        });
        Self {
            os: label(&host["os"]).unwrap_or_else(|| std::env::consts::OS.into()),
            arch: label(&host["arch"]).unwrap_or_else(|| std::env::consts::ARCH.into()),
            ram_total: host["ramTotal"].as_u64(),
            ram_free: host["ramFree"].as_u64(),
            nvidia_smi,
            gpus,
            drives: entries(&host["drives"])
                .filter_map(|d| {
                    Some(Drive {
                        name: label(&d["name"])?,
                        total: d["total"].as_u64(),
                        free: d["free"].as_u64(),
                    })
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn combines_multiple_cards_without_guessing_vram_from_display_adapter_data() {
        let host = json!({
            "os":"Windows 11", "arch":"X64", "ramTotal":34359738368_u64,
            "gpus":[{"name":"NVIDIA Model A","driver":"32.0.16.0000"},{"name":"내장 그래픽","driver":"31.2.1.1"}],
            "drives":[{"name":"D:\\","total":2000000000000_u64,"free":4222222222_u64}]
        });
        let data = Hardware::parse(
            &host,
            "1, NVIDIA Model A, 621.47, 16384, [N/A]\n0, NVIDIA Model A, 621.47, 8192, 384\n",
        );
        assert!(data.nvidia_smi);
        assert_eq!(data.gpus.len(), 3);
        assert_eq!(data.gpus[0].index, Some(0));
        assert_eq!(data.gpus[0].vram_total, Some(8 << 30));
        assert_eq!(data.gpus[0].vram_free, Some(384 << 20));
        assert_eq!(data.gpus[1].vram_free, None);
        assert_eq!(data.gpus[2].name, "내장 그래픽");
        assert_eq!(data.gpus[2].vram_total, None);
        assert_eq!(data.drives[0].free, Some(4222222222));
        assert_eq!(data.ram_total, Some(32 << 30));
        let fallback = Hardware::parse(&host, "No devices were found\n");
        assert!(!fallback.nvidia_smi);
        assert_eq!(fallback.gpus.len(), 2);
        assert!(
            fallback
                .gpus
                .iter()
                .all(|g| g.vram_total.is_none() && g.index.is_none())
        );
        let unknown = Hardware::parse(&Value::Null, "");
        assert!(unknown.gpus.is_empty() && unknown.ram_total.is_none());
        assert!(!unknown.os.is_empty() && !unknown.arch.is_empty());
    }

    #[test]
    fn stats_preserve_primary_order_and_only_export_numeric_cuda_argument() {
        let mut stats = json!({
            "system":{"comfyui_version":"0.49.0", "pytorch_version":"2.14.1+cu130",
                "ram_free":8192, "ram_total":16384, "argv":["private.py","--cuda-device","2","private-token"]},
            "devices":[
                {"type":"cuda","index":1,"name":"cuda:1 card A","vram_total":4096,"vram_free":1024},
                {"type":"cuda","index":0,"name":"cuda:0 card B","vram_total":512,"vram_free":256}
            ]
        });
        let data = serde_json::to_value(Server::parse(&stats).unwrap()).unwrap();
        assert_eq!(data["devices"][0]["index"], 1);
        assert_eq!(data["devices"][0]["vramTotal"], 4096);
        assert_eq!(data["devices"][0]["vramFree"], 1024);
        assert_eq!(data["devices"][1]["kind"], "cuda");
        assert_eq!(data["pytorchVersion"], "2.14.1+cu130");
        assert_eq!(data["ramFree"], 8192);
        assert_eq!(data["cudaDevice"], 2);
        assert!(!data.to_string().contains("private"));
        stats["system"]["argv"] = json!(["--cuda-device=GPU-private-id"]);
        assert_eq!(Server::parse(&stats).unwrap().cuda_device, None);
    }

    #[test]
    fn cpu_and_unknown_primary_never_claim_dedicated_vram() {
        let mut stats = json!({
            "system":{"comfyui_version":"0.49.0","argv":["--cuda-device","4"]},
            "devices":[{"type":"cpu","name":"cpu","vram_total":4096,"vram_free":128}]
        });
        let cpu = Server::parse(&stats).unwrap();
        assert_eq!(cpu.cuda_device, None);
        assert_eq!(cpu.devices[0].vram_total, None);
        assert_eq!(cpu.devices[0].vram_free, None);
        stats["devices"] = Value::Null;
        assert!(Server::parse(&stats).unwrap().devices.is_empty());
        assert!(
            Server::parse(&json!({"status":"ok"}))
                .unwrap_err()
                .to_string()
                .contains("PORT_CONFLICT")
        );
    }
    #[test]
    fn recognizes_non_cuda_devices_and_exports_only_known_memory_flags() {
        for (kind, version, backend) in [
            ("cuda", "2.14.1+rocm7.0", "rocm"),
            ("cuda", "2.14.1+cu130", "cuda"),
            ("xpu", "2.14.1+xpu", "xpu"),
            ("cpu", "2.14.1+cpu", "cpu"),
            ("privateuseone", "local", "privateuseone"),
        ] {
            let stats = json!({"system":{"comfyui_version":"0.49.0","pytorch_version":version,
                "argv":["private-path", "--cpu-vae", "--lowvram","--other","--bf16-unet","--fast-disk"]},
                "devices":[{"type":kind, "name":"device"}]});
            let result = Server::parse(&stats).unwrap();
            assert_eq!(result.backend, backend);
            assert_eq!(
                result.memory_flags,
                ["--lowvram", "--cpu-vae", "--bf16-unet", "--fast-disk"]
            );
            assert!(
                !serde_json::to_string(&result)
                    .unwrap()
                    .contains("private-path")
            );
        }
    }
}
