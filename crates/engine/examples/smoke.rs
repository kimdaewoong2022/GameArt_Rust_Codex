//! Optional local smoke test. Without an explicit data path all results are temporary.
#[path = "support/server_args.rs"]
mod server_args;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, edit_graph_hash, import_reference};
use gameart_studio::{Batch, ProjectInput, Style};
use std::{path::PathBuf, time::Instant};
use uuid::Uuid;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    ensure!(
        matches!(
            mode.as_str(),
            "" | "--generate" | "--simulate" | "--edit" | "--edges"
        ),
        "지원하지 않는 시험 모드"
    );
    let target = match mode.as_str() {
        "" | "--simulate" => None,
        _ => Some(server_args::parse(&mut args)?),
    };
    let temp;
    let base = if let Some(path) = args.next() {
        PathBuf::from(path)
    } else {
        temp = tempfile::tempdir()?;
        temp.path().to_owned()
    };
    ensure!(args.next().is_none(), "시험 폴더는 한 곳만 지정하세요.");
    let engine = Engine::open(&base)?;
    let simulate = mode == "--simulate";
    let edit = mode == "--edit";
    if !simulate {
        let start = Instant::now();
        let report = engine.diagnose(target.unwrap_or_else(|| engine.settings()))?;
        for check in &report.checks {
            println!("{} {} · {}", check.status, check.name, check.detail);
        }
        println!("{} · {:.1}s", report.status, start.elapsed().as_secs_f64());
        if mode.is_empty() {
            return Ok(());
        }
        ensure!(
            if edit {
                report.edit_ready
            } else {
                report.ready
            },
            "실제 생성 환경이 준비되지 않았습니다."
        );
    }
    let studio = &engine.studio;
    let project = studio.create_project(ProjectInput {
        name: if edit {
            "참조 편집 시험 · 호수".into()
        } else if simulate {
            "모의 제작 시험".into()
        } else {
            "씨앗 등대지기 · 바람곶".into()
        },
        genre: "탐험 어드벤처".into(),
        aspect: "16:9".into(),
        style: Style {
            style_reference_id: None,
            secondary_style_reference_id: None,
            palette_strength: 0,
            use_style_swatches: false,
            technique: String::new(),
            palette: "이끼색, 황동, 새벽빛".into(),
            line: "가는 잉크선".into(),
            detail: "수채 과슈".into(),
            lighting: "따뜻한 사광".into(),
            exclusions: "문자와 로고".into(),
        },
    })?;
    let pid = &project.id;
    if edit {
        return edit_fixture(&engine, pid);
    }
    let edges = mode == "--edges";
    for (kind, width, height, seed, prompt) in [
        (
            "character",
            if edges { 512 } else { 832 },
            if edges { 1536 } else { 1216 },
            "706113",
            "An original full-length character design illustration for a storybook exploration game. A young adult lighthouse keeper with short windblown silver hair and freckles, a long moss green hooded raincoat with a large mustard collar, brass boot buckles, dark teal trousers, sturdy brown boots. A glass seed lantern glowing amber hangs from a braided cord at her left hip. Three-quarter front view, one hand adjusting a tiny sprouting leaf on the lantern. Relaxed stance, entire figure with both boots visible, generous empty space above the head and below the feet. Single isolated figure on plain pale cream paper. Charming expressive face, crisp silhouette, delicate umber ink contours, hand-painted opaque gouache, golden dawn rim light, restrained detail.",
        ),
        (
            "background",
            if edges { 1536 } else { 1280 },
            if edges { 512 } else { 720 },
            "706114",
            "Wide side-scrolling exploration game background painting of a tiny windswept coastal village on terraced sea cliffs at sunrise. One tall ivory lighthouse capped with a moss green copper dome rises on the left third, its warm lantern an amber jewel. Tiny green tiled roofs, low stone walls and twisted pines follow the winding cliff. A calm turquoise bay opens to the right with pale blue islands fading into luminous mist. Clear wide empty level cobbled walking path crossing the entire bottom quarter. View from the side, strong separation of planes, long golden light, quiet open sky with three distant gulls. Fine umber ink lines and richly textured hand-painted opaque gouache on paper, atmospheric perspective. Uninhabited environment art, no typography.",
        ),
    ] {
        let batch: Batch = serde_json::from_value(serde_json::json!({
            "batchId":Uuid::new_v4().to_string(),"version":1,"kind":kind,"mode":if simulate{"simulation"}else{"real"},
            "prompt":prompt,"width":width,"height":height,"views":[""],"seeds":[seed],"excluded":[]
        }))?;
        engine.enqueue(pid, batch)?;
        let now = Instant::now();
        ensure!(engine.tick(pid)?, "작업 대기 중");
        let snapshot = studio.snapshot(pid)?;
        let job = snapshot.jobs.last().unwrap();
        println!(
            "{} · {}x{} · seed {} · {} · {:.1}s",
            kind,
            width,
            height,
            seed,
            job.state,
            now.elapsed().as_secs_f64()
        );
        if simulate {
            ensure!(
                job.state == "simulated" && job.output.is_none(),
                "시뮬레이션 상태 오류"
            );
        } else {
            let output = job.output.as_ref().context("출력 없음")?;
            println!(
                "{} · {} · {} · {}",
                studio.image_path(pid, &job.id)?.display(),
                output.sha256,
                output.graph_hash,
                output.server_version
            );
        }
    }
    Ok(())
}

/// Self-contained input for exercising the actual upload and edit path.
/// No user projects, downloaded artwork or original source files are required.
fn edit_fixture(engine: &Engine, pid: &str) -> Result<()> {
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
    let mut png = std::io::Cursor::new(Vec::new());
    lake.write_to(&mut png, image::ImageFormat::Png)?;
    let db = &engine.studio;
    let reference = import_reference(
        db,
        pid,
        "lake.png",
        &STANDARD.encode(png.into_inner()),
        true,
    )?;
    let batch = serde_json::from_value(serde_json::json!({
        "batchId":Uuid::new_v4().to_string(),"version":1,"kind":"background","mode":"real",
        "prompt":"Repaint this scene in detailed hand-painted gouache. Keep the composition, the sun, the mountain silhouettes and the horizon in place. Add pine forests and soft reflections on the lake.",
        "width":768,"height":512,"views":[""],"seeds":["706115"],"excluded":[],
        "referenceId":reference.id
    }))?;
    engine.enqueue(pid, batch)?;
    ensure!(engine.tick(pid)?, "GPU 사용 중 또는 대기열 정지");
    let jobs = db.snapshot(pid)?.jobs;
    let job = jobs.first().context("작업 없음")?;
    let output = job.output.as_ref().context("출력 없음")?;
    ensure!(
        job.reference_id.as_ref() == Some(&reference.id)
            && output.graph_hash == edit_graph_hash()
            && output.sha256 != reference.sha256,
        "편집 결과 또는 참조 연결 오류"
    );
    println!(
        "입력 · {} · {}",
        db.reference_path(pid, &reference.id)?.display(),
        reference.sha256
    );
    println!(
        "결과 · {} · {}",
        db.image_path(pid, &job.id)?.display(),
        serde_json::to_string(output)?
    );
    Ok(())
}
