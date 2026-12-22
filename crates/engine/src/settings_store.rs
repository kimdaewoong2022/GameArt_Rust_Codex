//! Recovery must never silently choose a new server or overwrite unreadable settings.
use crate::{
    diagnostics::{Check, Diagnosis, Settings},
    hardware::Hardware,
    weights::local_path,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
};

pub(super) fn load(base: &Path) -> Result<Settings> {
    let path = base.join("settings.json");
    local_path(&path)?;
    if !path.try_exists()? {
        return Ok(Settings::default());
    }
    let file = File::open(path)?;
    ensure!(file.metadata()?.len() <= 256 * 1024, "설정 파일 크기 초과");
    let settings: Settings = serde_json::from_reader(file)?;
    settings.dir()?;
    Ok(settings)
}

pub(super) fn recovery_report(settings: Settings) -> Diagnosis {
    Diagnosis {
        settings,
        checks: vec![Check {
            name: "연결 설정 복구 필요".into(),
            status: "error",
            detail: "SETTINGS_INVALID · settings.json을 읽을 수 없어 서버 연결과 실제 생성을 보류했습니다. 모델 폴더와 포트를 확인하고 저장하면 기존 설정의 사본을 보관합니다. 시뮬레이션과 백업은 계속 사용할 수 있습니다.".into(),
        }],
        hardware: Hardware::detect(), server: None, fingerprint: String::new(),
        trials: Vec::new(), ready: false, edit_ready: false, low_memory_edit_ready: false,
        status: "SETTINGS_INVALID",
    }
}

pub(super) fn save(base: &Path, settings: &Settings, recovery: bool) -> Result<Option<String>> {
    let path = base.join("settings.json");
    local_path(&path)?;
    let mut updated = tempfile::NamedTempFile::new_in(base)?;
    serde_json::to_writer_pretty(&mut updated, settings)?;
    updated.flush()?;
    updated.as_file().sync_all()?;
    let backup = if recovery && path.try_exists()? {
        let mut source =
            File::open(&path).context("기존 설정을 보관할 수 없어 저장을 중단했습니다.")?;
        let mut copy = tempfile::Builder::new()
            .prefix("settings-recovery-")
            .suffix(".json")
            .tempfile_in(base)?;
        io::copy(&mut source, &mut copy)?;
        copy.as_file().sync_all()?;
        let (_, saved) = copy.keep().map_err(|e| e.error)?;
        Some(
            saved
                .file_name()
                .context("설정 사본 이름 누락")?
                .to_string_lossy()
                .into_owned(),
        )
    } else {
        None
    };
    updated.persist(path)?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use std::fs;

    #[test]
    fn invalid_settings_block_connections_until_explicit_recovery() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old =
            br#"{"modelDir":"","comfyPort":8188,"lmPort":1234,"serverBackend":"unsupported"}"#;
        let path = root.path().join("settings.json");
        fs::write(&path, old)?;
        let engine = Engine::open(root.path())?;
        assert!(engine.connection_settings().is_err());
        let report = engine.diagnose(engine.settings())?;
        assert_eq!(report.status, "SETTINGS_INVALID");
        assert!(!report.ready && report.server.is_none());
        assert!(engine.generation_trial("", 512, 512, false).is_err());
        assert_eq!(fs::read(&path)?, old);
        let first = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let second = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let repaired = Settings {
            comfy_port: first.local_addr()?.port(),
            lm_port: second.local_addr()?.port(),
            model_dir: root.path().join("empty").to_string_lossy().into_owned(),
            ..Default::default()
        };
        drop((first, second));
        let report = engine.inspect_settings(repaired.clone(), true)?;
        assert!(report.checks.iter().any(|c| c.name == "설정 복구 완료"));
        assert_eq!(engine.connection_settings()?, repaired);
        assert_eq!(load(root.path())?, repaired);
        let backup = fs::read_dir(root.path())?
            .flatten()
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("settings-recovery-")
            })
            .unwrap();
        assert_eq!(fs::read(backup.path())?, old);
        Ok(())
    }

    #[test]
    fn invalid_ports_and_truncated_json_are_not_accepted() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("settings.json");
        for bad in ["{", r#"{"modelDir":"","comfyPort":1234,"lmPort":1234}"#] {
            fs::write(&path, bad)?;
            assert!(load(root.path()).is_err());
        }
        fs::write(path, r#"{"modelDir":"","comfyPort":8188,"lmPort":1234}"#)?;
        assert_eq!(load(root.path())?, Settings::default());
        Ok(())
    }
}
