//! Require an explicit destination for real generation examples, before opening
//! the QA workspace or reading user-supplied images. No desktop settings fallback.
use anyhow::{Context, Result, ensure};
use gameart_engine::Settings;

pub fn parse(args: &mut impl Iterator<Item = String>) -> Result<Settings> {
    let usage =
        "실제 시험에는 --server <ComfyUI 포트> --models <models 폴더의 절대 경로>가 필요합니다.";
    ensure!(args.next().as_deref() == Some("--server"), usage);
    let port = args.next().context(usage)?.parse::<u16>().context(usage)?;
    ensure!(args.next().as_deref() == Some("--models"), usage);
    let model_dir = args.next().context(usage)?;
    ensure!(port != 0 && !model_dir.trim().is_empty(), usage);
    let settings = Settings {
        comfy_port: port,
        model_dir,
        ..Settings::default()
    };
    let models = settings.dir()?;
    ensure!(models.is_dir(), "지정한 models 폴더를 확인하세요.");
    eprintln!(
        "실제 시험 대상 127.0.0.1:{port} · {} · 서버에 입력·결과와 이력이 남을 수 있습니다.",
        models.display()
    );
    Ok(settings)
}
