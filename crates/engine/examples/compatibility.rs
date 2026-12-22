//! Opt-in hardware checks. Stdout contains only one JSON object per line.
//! The workspace is disposable. ComfyUI may retain inputs, outputs and history.
#[path = "support/server_args.rs"]
mod server_args;

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::hardware::Hardware;
use gameart_engine::{
    Diagnosis, Engine, Settings, automatic, graph_hash_for_job, import_reference,
};
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read},
    process::ExitCode,
    time::{Duration, Instant},
};

const USAGE: &str = "compatibility --hardware (서버 연결 및 생성 없음) 또는 \
    compatibility --server PORT --models DIR (--standard|--low) \
    (--text512|--target|--edit|--suite|--guard6). 호수 시험 한 건, --suite 호수 3건, \
    --guard6 저메모리 경비병 6건. 실제 서버에 입력·결과와 이력이 남습니다.";

type Trial = (u32, u32, bool);

enum Plan {
    Lake(Vec<Trial>),
    Guard,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<(Settings, Plan)> {
    let mut settings = server_args::parse(&mut args)?;
    settings.low_memory = match args.next().as_deref() {
        Some("--standard") => false,
        Some("--low") => true,
        _ => anyhow::bail!(USAGE),
    };
    let small = (512, 512, false);
    let target = if settings.low_memory {
        (624, 912, false)
    } else {
        (832, 1216, false)
    };
    let edit = (768, 512, true);
    let plan = match args.next().as_deref() {
        Some("--text512") => Plan::Lake(vec![small]),
        Some("--target") => Plan::Lake(vec![target]),
        Some("--edit") => Plan::Lake(vec![edit]),
        Some("--suite") => Plan::Lake(vec![small, target, edit]),
        Some("--guard6") if settings.low_memory => Plan::Guard,
        _ => anyhow::bail!(USAGE),
    };
    ensure!(args.next().is_none(), USAGE);
    Ok((settings, plan))
}

// Never relay exception text, raw server responses, file paths or job IDs.
fn code(error: &str) -> &'static str {
    if error.starts_with("ComfyUI 대기열이 비어 있음을 확인할 수 없습니다") {
        return "QUEUE_UNKNOWN";
    }
    if error.contains("환경이 변경되었습니다") {
        return "ENVIRONMENT_CHANGED";
    }
    [
        "SUBMIT_UNKNOWN",
        "GPU_BUSY",
        "GPU_OOM",
        "RAM_OOM",
        "STORAGE_FULL",
        "SERVER_OFFLINE",
        "VERSION_MISMATCH",
        "PORT_CONFLICT",
        "MODEL_MISSING",
        "MODEL_POINTER",
        "PARTIAL_FILE",
        "HTML_RESPONSE",
        "NODE_MISSING",
        "SIZE_MISMATCH",
        "HASH_MISMATCH",
        "GRAPH_INCOMPATIBLE",
        "GPU_RUNTIME",
        "ENVIRONMENT_CHANGED",
        "QUEUE_BUSY",
        "QUEUE_UNKNOWN",
        "NOT_READY",
        "OUTPUT_INVALID",
    ]
    .into_iter()
    .find(|label| error.contains(label))
    .unwrap_or(if error.starts_with("완료 미확인") {
        "SUBMIT_UNKNOWN"
    } else {
        "CHECK_FAILED"
    })
}

// Restrict displayed labels to version/device text, even on misconfigured servers.
fn label(value: &str) -> Option<&str> {
    value
        .chars()
        .all(|c| c.is_alphanumeric() || " ._+-():[]®™".contains(c))
        .then_some(value)
}

// Keep the display adapter list separate from the server's active compute device.
// In particular, never publish drive paths or guess VRAM for WMI-only adapters.
fn hardware_summary(host: &Hardware) -> Value {
    let adapters: Vec<_> = host
        .gpus
        .iter()
        .map(|gpu| {
            json!({
                "smiIndex":gpu.index, "name":label(&gpu.name), "driver":gpu.driver.as_deref().and_then(label),
                "vramTotal":gpu.vram_total, "vramFree":gpu.vram_free
            })
        })
        .collect();
    json!({
        "event":"hardware","os":label(&host.os),"arch":label(&host.arch),
        "ramTotal":host.ram_total,"ramFree":host.ram_free,
        "adapters":adapters,"nvidiaSmi":host.nvidia_smi
    })
}

fn describe(report: &Diagnosis, count: usize) {
    println!("{}", hardware_summary(&report.hardware));
    let server = report.server.as_ref();
    let device = server.and_then(|s| s.devices.first());
    let event = json!({
        "event":"environment","maxJobs":count,"lowMemory":report.settings.low_memory,
        "textReady":report.ready,"editReady":report.edit_ready,
        "lowEditReady":report.low_memory_edit_ready,
        "comfy":server.and_then(|s| label(&s.version)),
        "torch":server.and_then(|s| s.pytorch_version.as_deref()).and_then(label),
        "backend":server.and_then(|s| label(&s.backend)),"flags":server.map(|s| &s.memory_flags),
        "deviceIndex":device.and_then(|d| d.index),"cudaDevice":server.and_then(|s| s.cuda_device),
        "device":device.and_then(|d| label(&d.name)), "vramTotal":device.map(|d| d.vram_total),
        "vramFree":device.map(|d| d.vram_free),
        "ramTotal":report.hardware.ram_total,"ramFree":report.hardware.ram_free,
        "errors":report.checks.iter().filter(|c| c.status=="error").map(|c| code(&c.detail)).collect::<Vec<_>>(),
    });
    println!("{event}");
}

fn lake(engine: &Engine, report: &Diagnosis, trials: &[Trial]) -> Result<()> {
    let low = report.settings.low_memory;
    let editing = if low {
        report.low_memory_edit_ready
    } else {
        report.edit_ready
    };
    ensure!(
        trials
            .iter()
            .all(|&(_, _, edit)| if edit { editing } else { report.ready }),
        "NOT_READY"
    );
    for (i, &(width, height, edit)) in trials.iter().enumerate() {
        println!(
            "{}",
            json!({"event":"start","job":i+1,"width":width,"height":height,"edit":edit})
        );
        // The engine holds its inspection lock, checks /prompt and verifies
        // the stored image's hash, PNG decoding and dimensions before success.
        let after = engine.generation_trial(&report.fingerprint, width, height, edit)?;
        let r = after.trials.first().context("OUTPUT_INVALID")?;
        ensure!(
            (r.width, r.height, r.edit, r.low_memory) == (width, height, edit, low)
                && r.fingerprint == report.fingerprint,
            "OUTPUT_INVALID"
        );
        let status = if r.success { "OK" } else { code(&r.detail) };
        println!(
            "{}",
            json!({"event":"result","job":i+1,"status":status,"elapsedMs":r.elapsed_ms})
        );
        ensure!(r.success, "{status}");
        ensure!(
            after.fingerprint == report.fingerprint,
            "ENVIRONMENT_CHANGED"
        );
    }
    Ok(())
}

fn guard_reference(engine: &Engine) -> Result<(String, String)> {
    let input = json!({
        "name":"경비병 호환성 시험", "genre":"풍경", "aspect":"1:1",
        "style":{
            "palette":"노을","line":"연필","detail":"수채화",
            "lighting":"해질녘","exclusions":"문자"
        }
    });
    let pid = engine
        .studio
        .create_project(serde_json::from_value(input)?)?
        .id;
    let strip = image::load_from_memory(include_bytes!(
        "../../../docs/images/shield-guard-views.jpg"
    ))?;
    let mut png = Cursor::new(Vec::new());
    strip
        .crop_imm(0, 0, strip.width() / 4, strip.height())
        .resize_exact(624, 912, image::imageops::FilterType::Lanczos3)
        .write_to(&mut png, image::ImageFormat::Png)?;
    let rid = import_reference(
        &engine.studio,
        &pid,
        "guard.png",
        &STANDARD.encode(png.into_inner()),
        true,
    )?
    .id;
    Ok((pid, rid))
}

fn idle(data: &Value) -> Result<()> {
    let count = data["exec_info"]["queue_remaining"]
        .as_u64()
        .context("QUEUE_UNKNOWN")?;
    ensure!(count == 0, "QUEUE_BUSY");
    Ok(())
}

fn guard(engine: &Engine, report: &Diagnosis) -> Result<()> {
    ensure!(
        report.settings.low_memory && report.low_memory_edit_ready,
        "NOT_READY"
    );
    let (pid, rid) = guard_reference(engine)?;
    engine.enqueue_character_set(&pid, &rid, 1, 92741)?;
    let db = &engine.studio;
    let jobs = db.snapshot(&pid)?.jobs;
    ensure!(
        jobs.len() == 6
            && jobs
                .iter()
                .all(|j| j.low_memory && j.attempt == 0 && j.retry_of.is_none())
    );
    let http = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(5))
        .build()?;
    let url = format!("http://127.0.0.1:{}/prompt", report.settings.comfy_port);
    for (i, expected) in jobs.iter().enumerate() {
        let current = engine.diagnose(report.settings.clone())?;
        ensure!(
            current.fingerprint == report.fingerprint,
            "ENVIRONMENT_CHANGED"
        );
        ensure!(current.low_memory_edit_ready, "NOT_READY");
        let (width, height) = if i < 3 { (624, 912) } else { (768, 768) };
        ensure!((expected.width, expected.height) == (width, height));
        println!(
            "{}",
            json!({"event":"start","job":i+1,"width":width,"height":height,"edit":true})
        );
        let start = Instant::now();
        loop {
            let response = http.get(&url).send().context("SERVER_OFFLINE")?;
            ensure!(response.status().is_success(), "QUEUE_UNKNOWN");
            idle(&serde_json::from_reader(response.take(65536)).context("QUEUE_UNKNOWN")?)?;
            // Only a still-unclaimed job may wait for the local GPU lock.
            // Do not tick an unchecked output: that could auto-schedule a retry.
            let j = db.job(&pid, &expected.id)?;
            ensure!(j.attempt == 0 && j.state == "queued" && db.pending_check(&pid)?.is_none());
            if engine.tick(&pid)? {
                break;
            }
            ensure!(start.elapsed() < Duration::from_secs(3), "GPU_BUSY");
            std::thread::sleep(Duration::from_millis(125));
        }
        let job = db.pending_check(&pid)?.context("OUTPUT_INVALID")?;
        ensure!(job.id == expected.id && job.attempt == 1, "OUTPUT_INVALID");
        let out = job.output.as_ref().context("OUTPUT_INVALID")?;
        ensure!(
            out.graph_hash == graph_hash_for_job(expected),
            "OUTPUT_INVALID"
        );
        let reason = automatic::assess(db, &pid, &job)?;
        // A failed assessment is final in this temporary project, never a retry.
        db.record_check(
            &pid,
            &job.id,
            if reason.is_none() { Ok(None) } else { Err(()) },
        )?;
        println!(
            "{}",
            json!({"event":"result","job":i+1,"status":"OK","elapsedMs":out.elapsed_ms,"manualReview":reason})
        );
    }
    ensure!(db.snapshot(&pid)?.jobs.len() == 6 && db.pending_check(&pid)?.is_none());
    ensure!(
        engine.diagnose(report.settings.clone())?.fingerprint == report.fingerprint,
        "ENVIRONMENT_CHANGED"
    );
    Ok(())
}

fn run(settings: Settings, plan: Plan) -> Result<()> {
    let root = tempfile::tempdir()?;
    let engine = Engine::open(root.path())?;
    let report = engine.diagnose(settings)?;
    let count = match &plan {
        Plan::Lake(t) => t.len(),
        Plan::Guard => 6,
    };
    describe(&report, count);
    match plan {
        Plan::Lake(t) => lake(&engine, &report, &t)?,
        Plan::Guard => guard(&engine, &report)?,
    }
    println!("{}", json!({"event":"complete","jobs":count,"retries":0}));
    Ok(())
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--hardware") && args.len() == 1 {
        println!("{}", hardware_summary(&Hardware::detect()));
        return ExitCode::SUCCESS;
    }
    let Ok((settings, plan)) = parse(args) else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    if let Err(error) = run(settings, plan) {
        println!(
            "{}",
            json!({"event":"stopped","code":code(&format!("{error:#}"))})
        );
        eprintln!("자동 재전송하지 않습니다. 재실행 전에 서버 이력을 확인하세요.");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_display_inventory_omits_paths_and_does_not_infer_compute_support() {
        use gameart_engine::hardware::{Drive, Gpu};
        let host = Hardware {
            os: "Windows".into(),
            arch: "X64".into(),
            ram_total: Some(123),
            ram_free: None,
            nvidia_smi: false,
            drives: vec![Drive {
                name: "sensitive".into(),
                total: None,
                free: None,
            }],
            gpus: vec![Gpu {
                index: None,
                name: "AMD Radeon(TM) Graphics".into(),
                driver: Some("C:/private/file".into()),
                vram_total: None,
                vram_free: None,
            }],
        };
        let summary = hardware_summary(&host);
        assert_eq!(summary["adapters"][0]["name"], "AMD Radeon(TM) Graphics");
        assert_eq!(summary["adapters"][0]["vramTotal"], Value::Null);
        assert!(summary.get("backend").is_none());
        assert!(!summary.to_string().contains("sensitive"));
        assert!(!summary.to_string().contains("private"));
    }

    #[test]
    fn selection_never_defaults_to_generation() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().to_str().unwrap();
        let parse_case = |end: &[&str]| {
            parse(
                ["--server", "8189", "--models", dir]
                    .into_iter()
                    .chain(end.iter().copied())
                    .map(String::from),
            )
        };
        for bad in [
            &[][..],
            &["--edit"],
            &["--standard"],
            &["--standard", "--guard6"],
            &["--low", "--suite", "--edit"],
            &["--low", "--unknown"],
        ] {
            assert!(parse_case(bad).is_err());
        }
        for (profile, target) in [
            ("--low", (624, 912, false)),
            ("--standard", (832, 1216, false)),
        ] {
            let cases = [
                ("--text512", (512, 512, false)),
                ("--target", target),
                ("--edit", (768, 512, true)),
            ];
            for (name, expected) in cases {
                let (settings, Plan::Lake(tasks)) = parse_case(&[profile, name]).unwrap() else {
                    panic!()
                };
                assert_eq!(tasks, [expected]);
                assert_eq!(settings.low_memory, profile == "--low");
                assert_eq!(settings.comfy_port, 8189);
            }
            let (_, Plan::Lake(all)) = parse_case(&[profile, "--suite"]).unwrap() else {
                panic!()
            };
            assert_eq!(all, cases.map(|(_, t)| t));
        }
        assert!(matches!(
            parse_case(&["--low", "--guard6"]),
            Ok((_, Plan::Guard))
        ));
        assert_eq!(temp.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn only_explicitly_idle_queue_permits_guard_submission() {
        for bad in [
            json!(null),
            json!({}),
            json!({"exec_info":{"queue_remaining":"0"}}),
            json!({"exec_info":{"queue_remaining":-1}}),
            json!({"exec_info":{"queue_remaining":1}}),
        ] {
            assert!(idle(&bad).is_err());
        }
        idle(&json!({"exec_info":{"queue_remaining":0}})).unwrap();
    }

    #[test]
    fn report_rejects_paths_and_unconfirmed_ids() {
        assert_eq!(
            label("cuda:0 NVIDIA GeForce RTX 5070 Ti : cudaMallocAsync"),
            Some("cuda:0 NVIDIA GeForce RTX 5070 Ti : cudaMallocAsync")
        );
        assert_eq!(label("2.14.1+cu130"), Some("2.14.1+cu130"));
        for s in ["D:/private/test", "x@y", "private\\a", "x\ny"] {
            assert_eq!(label(s), None);
        }
        assert_eq!(code("완료 미확인 · private execution ID"), "SUBMIT_UNKNOWN");
        assert_eq!(code("GPU_OOM · OOM_DECODE · private"), "GPU_OOM");
        assert_eq!(
            code("선택한 생성 방식 또는 환경이 변경되었습니다."),
            "ENVIRONMENT_CHANGED"
        );
        for key in ["MODEL_POINTER", "PARTIAL_FILE", "HTML_RESPONSE"] {
            assert_eq!(code(&format!("{key} · private")), key);
        }
        assert_eq!(code("private"), "CHECK_FAILED");
    }

    #[test]
    fn public_guard_preview_stays_local_and_orders_six_distinct_cuts() -> Result<()> {
        let root = tempfile::tempdir()?;
        let engine = Engine::open(root.path())?;
        let (pid, rid) = guard_reference(&engine)?;
        let db = &engine.studio;
        let batches = automatic::plan_with_memory(db, &pid, &rid, 1, 92741, true)?;
        db.enqueue_character_set(&pid, batches)?;
        let jobs = db.snapshot(&pid)?.jobs;
        assert_eq!(jobs.len(), 6);
        for (i, j) in jobs.iter().enumerate() {
            assert_eq!(j.view, gameart_studio::CHARACTER_VIEWS[i]);
            assert_eq!(
                (j.width, j.height),
                if i < 3 { (624, 912) } else { (768, 768) }
            );
            assert_eq!(j.state, "queued");
            assert!(j.low_memory && j.attempt == 0 && j.retry_of.is_none());
        }
        Ok(())
    }
}
