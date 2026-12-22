//! Archive the *actual* ComfyUI inputs to the colour stage. Avoid estimating
//! correction by requesting a second render with the same seed.
use crate::{
    PEOPLE, PLACES,
    compare::{
        palette::{overlap, palette, scores},
        png,
    },
};
use anyhow::{Context, Result, ensure};
use gameart_engine::apply_project_palette;
use gameart_studio::{Job, Snapshot, Studio};
use image::{Rgb, RgbImage, imageops};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, path::Path};

const LABELS: [&str; 6] = [
    "P0 · 문구",
    "P1 · 한 장",
    "전체 · 보정 전",
    "전체 · 60%",
    "부분 · 보정 전",
    "부분 · 60%",
];

fn before(root: &Path, job: &Job) -> Result<Vec<u8>> {
    let path = root.join(format!("comparison/{}-raw.png", job.id));
    if path.exists() {
        return Ok(fs::read(path)?);
    }
    let dir = std::env::current_dir()?.join(".runtime/ComfyUI/output/gameart");
    let prefix = format!("{}_{}_", job.id, job.attempt);
    let mut files = Vec::new();
    for file in fs::read_dir(dir)? {
        let file = file?;
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix) && name.ends_with(".png") && file.file_type()?.is_file() {
            files.push(file.path());
        }
    }
    ensure!(
        files.len() == 1,
        "보정 전 원본을 하나로 확인할 수 없습니다 · {prefix}"
    );
    Ok(fs::read(&files[0])?)
}

fn grid(root: &Path, paths: &[&str], name: &str, cols: u32, w: u32, h: u32) -> Result<()> {
    let rows = (paths.len() as u32).div_ceil(cols);
    let mut canvas = RgbImage::from_pixel((w + 6) * cols - 6, (h + 6) * rows - 6, Rgb([255; 3]));
    for (i, path) in paths.iter().enumerate() {
        let img = image::open(root.join(path))?.thumbnail(w, h).into_rgb8();
        let n = i as u32;
        imageops::replace(
            &mut canvas,
            &img,
            ((w + 6) * (n % cols) + (w - img.width()) / 2).into(),
            ((h + 6) * (n / cols) + (h - img.height()) / 2).into(),
        );
    }
    canvas.save(root.join(name))?;
    Ok(())
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub(super) fn write(studio: &Studio, root: &Path, s: &Snapshot) -> Result<()> {
    let pid = &s.project.id;
    let jobs = &s.jobs;
    fs::create_dir_all(root.join("comparison"))?;
    let mut paths: Vec<Vec<String>> = vec![vec![]; 6];
    let mut manifest = Vec::new();
    let mut largest_diff = 0u8;
    for i in 0..12 {
        paths[0].push(png(pid, &jobs[i]));
        paths[1].push(png(pid, &jobs[i + 13]));
        for (col, j) in [(2, &jobs[i + 27]), (4, &jobs[i + 39])] {
            let raw = before(root, j)?;
            let corrected = apply_project_palette(studio, pid, j, &raw)?;
            let saved = image::open(root.join(png(pid, j)))?.into_rgb8();
            let result = image::load_from_memory(&corrected)?.into_rgb8();
            let ungraded = image::load_from_memory(&raw)?.into_rgb8();
            ensure!(
                saved.dimensions() == result.dimensions()
                    && result.dimensions() == (j.width, j.height)
            );
            ensure!(ungraded != result, "보정 전후의 픽셀 값이 같습니다.");
            let difference = saved
                .as_raw()
                .iter()
                .zip(result.as_raw())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            largest_diff = largest_diff.max(difference);
            let original = format!("comparison/{}-raw.png", j.id);
            let final_png = format!("comparison/{}-60.png", j.id);
            fs::write(root.join(&original), &raw)?;
            fs::write(root.join(&final_png), &corrected)?;
            manifest.push(json!({"jobId":j.id, "version":j.version, "seed":j.seed,
                "generated":original,"generatedSha256":digest(&raw),"corrected":final_png,
                "correctedSha256":digest(&corrected),"saved":png(pid,j),"maxChannelDifferenceFromSaved":difference}));
            paths[col].push(original);
            paths[col + 1].push(final_png);
        }
    }
    println!("저장 결과와 팔레트 재계산의 최대 채널 차이 {largest_diff}/255");
    let sources = [png(pid, &jobs[25]), png(pid, &jobs[26])];
    let anchors = [
        palette(&root.join(&sources[0]))?,
        palette(&root.join(&sources[1]))?,
    ];
    let mut rows = String::new();
    let mut stats = Vec::new();
    for (index, group) in paths.iter().enumerate() {
        let p = group
            .iter()
            .map(|path| palette(&root.join(path)))
            .collect::<Result<Vec<_>>>()?;
        let [cross, repeat, _] = scores(&p, &anchors[0]);
        let source = p
            .iter()
            .enumerate()
            .map(|(i, image)| overlap(image, &anchors[usize::from(i >= 6)]))
            .sum::<f64>()
            / 12.;
        let label = LABELS[index];
        println!(
            "{label} · 캐릭터와 배경 {cross:.2} · 같은 대상 {repeat:.2} · 종류별 기준 {source:.2}"
        );
        stats.push(json!({"group":label,"cross":cross,"repeat":repeat,"sameKindReference":source}));
        writeln!(
            rows,
            "<tr><th scope=\"row\">{label}</th><td>{cross:.1}%</td><td>{repeat:.1}%</td><td>{source:.1}%</td></tr>"
        )?;
    }
    fs::write(
        root.join("comparison/metrics.json"),
        serde_json::to_vec_pretty(&json!({"measurements":stats,"renders":manifest}))?,
    )?;
    let mut html = include_str!("style_report.html")
        .replace("{{difference}}", &largest_diff.to_string())
        .replace("{{source1}}", &sources[0])
        .replace("{{source2}}", &sources[1])
        .replace("{{rows}}", &rows);
    for (subject, (name, _)) in PEOPLE.iter().chain(&PLACES).enumerate() {
        for i in [subject * 2, subject * 2 + 1] {
            let seed = &jobs[i].seed;
            writeln!(
                html,
                "<section id=\"s{seed}\" class=\"{}\"><h2>{name} <small>시드 {seed}</small></h2><div class=\"grid\">",
                if i < 6 { "person" } else { "place" }
            )?;
            for col in [0, 1, 2, 3, 4, 5] {
                let path = &paths[col][i];
                writeln!(
                    html,
                    r#"<figure class="c{col}"><figcaption>{}</figcaption><a href="{path}"><img loading="lazy" alt="{name} {}" src="{path}"></a></figure>"#,
                    LABELS[col], LABELS[col]
                )?;
            }
            html.push_str("</div><details><summary>실제 전달한 프롬프트</summary>");
            for (label, index) in [
                ("P0", i),
                ("P1", i + 13),
                ("전체", i + 27),
                ("부분", i + 39),
            ] {
                let job = jobs.get(index).context("시드별 작업 누락")?;
                let prompt = job
                    .prompt
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                writeln!(
                    html,
                    r#"<b>{label}</b> · <a href="{}">작업에 저장된 원본</a><p>{prompt}</p>"#,
                    png(pid, job)
                )?;
            }
            html.push_str("</details></section>");
        }
    }
    fs::write(root.join("pair.html"), html)?;
    let people: Vec<_> = [0, 1, 5]
        .iter()
        .flat_map(|&n: &usize| paths[n][..6].iter().map(String::as_str))
        .collect();
    grid(root, &people, "comparison/people.jpg", 6, 221, 323)?;
    let places: Vec<_> = (6..12)
        .flat_map(|i| [0, 1, 5].map(|n| paths[n][i].as_str()))
        .collect();
    grid(root, &places, "comparison/places.jpg", 3, 480, 270)?;
    let detail: Vec<_> = [0, 2, 4]
        .into_iter()
        .flat_map(|i| [2, 3, 4, 5].map(|n| paths[n][i].as_str()))
        .collect();
    grid(root, &detail, "comparison/reference-modes.jpg", 4, 260, 380)?;
    grid(
        root,
        &[&sources[0], &sources[1]],
        "comparison/references.jpg",
        2,
        580,
        340,
    )?;
    println!("{}", root.join("pair.html").display());
    Ok(())
}
