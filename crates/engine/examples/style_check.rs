//! Opt-in review of six subjects with two seeds each, all in one new project.
#[path = "support/style_compare.rs"]
mod compare;
#[path = "support/style_pair.rs"]
mod pair;
#[path = "support/server_args.rs"]
mod server_args;
mod support;

use anyhow::{Context, Result, ensure};
use gameart_engine::{Engine, graph_hash};
use gameart_studio::Job;
use image::{GenericImageView, Rgb, RgbImage, imageops};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fmt::Write, fs, path::Path};
use uuid::Uuid;

const PEOPLE: [(&str, &str); 3] = [
    (
        "등대지기",
        "A young adult lighthouse keeper with a short windswept bob, freckles, a hooded oilskin coat, tall rubber boots and a small brass lantern hanging from a belt.",
    ),
    (
        "조선공",
        "A stocky middle-aged shipwright with a curly beard, a knitted watch cap, rolled sleeves, a heavy tool apron, sturdy shoes and a wooden mallet in his hand.",
    ),
    (
        "항해사",
        "An elderly woman navigator with a long silver braid, round spectacles, a high-collared jacket, wide trousers and ankle boots. She holds a folded nautical chart under one arm.",
    ),
];
const PLACES: [(&str, &str); 3] = [
    (
        "등대 마을",
        "A lighthouse with a domed lantern room high on the left cliff overlooks a fishing village. Small cottages and windswept pines step down to a calm bay.",
    ),
    (
        "조선소",
        "A wooden shipyard. A small sailboat rests on trestles under a timber gantry. Behind it are sheds, coils of rope and distant harbor cranes.",
    ),
    (
        "항해 관측소",
        "A hilltop maritime observatory with a large copper dome and a brass telescope. An arched stone viaduct connects it to a distant headland across the inlet.",
    ),
];

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let action = args.next();
    let previous = match action.as_deref() {
        Some("--generate") => None,
        Some("--compare" | "--report" | "--pair-sources" | "--pair" | "--pair-report") => Some(
            Uuid::parse_str(&args.next().context("P0 실행 UUID가 필요합니다.")?)?,
        ),
        _ => anyhow::bail!(
            "--generate 또는 --compare/--pair-sources/--pair <실행 UUID> 뒤에 --server <포트> --models <절대 경로>를 지정하세요. 보고서만 열려면 --report/--pair-report <실행 UUID>를 사용하세요."
        ),
    };
    let target = match action.as_deref() {
        Some("--report" | "--pair-report") => None,
        _ => Some(server_args::parse(&mut args)?),
    };
    ensure!(args.next().is_none(), "예상하지 못한 인수");
    let root = std::env::current_dir()?
        .join(".local/style-check")
        .join(previous.unwrap_or_else(Uuid::new_v4).to_string());
    if previous.is_some() {
        ensure!(
            root.join("jobs.json").is_file(),
            "P0 시험 결과를 찾을 수 없습니다."
        );
    }
    println!("시험 폴더 {}", root.display());
    let engine = Engine::open(&root)?;
    if action.as_deref() == Some("--report") {
        return compare::run(&engine, &root, false);
    }
    if action.as_deref() == Some("--pair-report") {
        return pair::run(&engine, &root, "report");
    }
    let report = engine.diagnose(target.context("실제 생성 서버 설정이 필요합니다.")?)?;
    for c in &report.checks {
        if c.status == "error" {
            eprintln!("{} · {}", c.name, c.detail);
        }
    }
    ensure!(report.ready, "실제 문구 생성 환경을 확인하세요.");
    if action.as_deref() == Some("--pair-sources") {
        return pair::run(&engine, &root, "sources");
    }
    if previous.is_some() {
        ensure!(
            report.edit_ready,
            "화풍 이미지 참조를 위해 편집 환경을 확인하세요."
        );
        if action.as_deref() == Some("--pair") {
            return pair::run(&engine, &root, "generate");
        }
        return compare::run(&engine, &root, true);
    }
    let project = engine.studio.create_project(serde_json::from_value(json!({
        "name":"바람곶 항해일지", "genre":"해양 어드벤처", "aspect":"16:9",
        "style":{
            "technique":"Opaque gouache strokes leave dry, broken edges on textured paper.",
            "palette":"deep navy, muted sea green and warm ivory with small coral red accents",
            "line":"fine dark navy ink contours with tapered ends",
            "lighting":"soft light from the upper left with simple cool shadows",
            "detail":"simplified shapes, visible brush texture, vintage storybook illustration",
            "exclusions":"lettering, logos, watermarks, decorative borders"
        }
    }))?)?;
    let pid = &project.id;
    println!("프로젝트 {pid}");
    let style = project.style.apply_to_prompt("")?;
    for label in [
        "Art style:",
        "Color palette:",
        "Line weight:",
        "Lighting:",
        "Level of detail:",
        "Avoid:",
    ] {
        ensure!(
            style.matches(label).count() == 1,
            "공통 설정 누락 또는 중복 · {label}"
        );
    }
    let mut hashes = HashSet::new();
    let mut gallery = String::from(include_str!("support/style_gallery.html"));
    for (i, (name, subject)) in PEOPLE.iter().chain(&PLACES).enumerate() {
        let (kind, width, height, prompt) = if i < PEOPLE.len() {
            (
                "character",
                832,
                1216,
                format!(
                    "One full-length character for a coastal adventure game. {subject} Standing facing the viewer, centered on plain ivory paper, entire figure from head to feet visible with generous empty margins."
                ),
            )
        } else {
            (
                "background",
                1280,
                720,
                format!(
                    "Side-scrolling coastal adventure game environment. {subject} A clear level walking path runs across the entire lower quarter. Open sky. Uninhabited."
                ),
            )
        };
        let seed = 43101 + i * 10;
        let jobs = support::generate(
            &engine,
            pid,
            json!({
                "kind":kind, "width":width, "height":height, "prompt":prompt, "projectStyle":true,
                "views":[""],"seeds":[seed.to_string(),(seed+1).to_string()]
            }),
        )?;
        ensure!(jobs.len() == 2);
        writeln!(gallery, "<section><h2>{name}</h2><div>")?;
        for job in &jobs {
            ensure!(job.project_style && job.version == project.version && job.kind == kind);
            ensure!(job.base_prompt == prompt && job.prompt == format!("{prompt}\n{style}"));
            let output = job.output.as_ref().context("검증 결과 누락")?;
            ensure!(output.graph_hash == graph_hash() && hashes.insert(output.sha256.clone()));
            let path = format!("projects/{pid}/originals/{}.png", job.id);
            let data = fs::read(root.join(&path))?;
            ensure!(format!("{:x}", Sha256::digest(&data)) == output.sha256);
            ensure!(image::load_from_memory(&data)?.dimensions() == (width, height));
            ensure!((output.width, output.height) == (width, height));
            writeln!(
                gallery,
                r#"<figure><a href="{path}"><img alt="{name} 시드 {0}" src="{path}" width="{width}" height="{height}"></a><figcaption>시드 {0} · {width} × {height}</figcaption></figure>"#,
                job.seed
            )?;
        }
        // All prompt text comes from the six fixed fixtures above.
        writeln!(
            gallery,
            "</div><details><summary>최종 프롬프트</summary><p>{}</p></details></section>",
            jobs[0].prompt
        )?;
    }
    let snapshot = engine.studio.snapshot(pid)?;
    ensure!(hashes.len() == 12 && snapshot.jobs.len() == 12);
    sheet(&root, pid, &snapshot.jobs[..6], "characters", 6, 260, 380)?;
    sheet(&root, pid, &snapshot.jobs[6..], "backgrounds", 2, 640, 360)?;
    fs::write(root.join("review.html"), gallery)?;
    fs::write(
        root.join("jobs.json"),
        serde_json::to_vec_pretty(&snapshot)?,
    )?;
    println!(
        "12개 원본·스타일 문구·시드·해시 검증 완료 · 육안 비교 {}",
        root.join("review.html").display()
    );
    Ok(())
}

fn sheet(
    root: &Path,
    pid: &str,
    jobs: &[Job],
    name: &str,
    cols: u32,
    w: u32,
    h: u32,
) -> Result<()> {
    let rows = (jobs.len() as u32).div_ceil(cols);
    let mut grid = RgbImage::from_pixel((w + 6) * cols - 6, (h + 6) * rows - 6, Rgb([255; 3]));
    for (index, job) in jobs.iter().enumerate() {
        let source = image::open(root.join(format!("projects/{pid}/originals/{}.png", job.id)))?;
        let thumb = source.thumbnail(w, h).into_rgb8();
        let n = index as u32;
        imageops::replace(
            &mut grid,
            &thumb,
            ((n % cols) * (w + 6)).into(),
            ((n / cols) * (h + 6)).into(),
        );
    }
    grid.save(root.join(format!("{name}.jpg")))?;
    Ok(())
}
