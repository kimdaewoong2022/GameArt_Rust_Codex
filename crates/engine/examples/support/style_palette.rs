//! Descriptive colour overlap. Contains no learned or semantic style score.
use anyhow::{Result, ensure};
use gameart_studio::Snapshot;
use std::{fmt::Write, path::Path};

// Fixed thresholds for both character sheets and landscapes. Ignore near-white
// paper so a matching blank margin cannot dominate two foregrounds.
pub(crate) type Palette = [f64; 512];

pub(crate) fn palette(path: &Path) -> Result<Palette> {
    let mut bins = [0.; 512];
    let mut count = 0u64;
    for pixel in image::open(path)?.into_rgb8().pixels() {
        if pixel.0.iter().all(|&v| v >= 225) {
            continue;
        }
        let [r, g, b] = pixel.0.map(|v| usize::from(v / 32));
        bins[(r * 8 + g) * 8 + b] += 1.;
        count += 1;
    }
    ensure!(count > 0, "비교할 색상 없음");
    Ok(bins.map(|n| n / count as f64))
}

pub(crate) fn overlap(a: &Palette, b: &Palette) -> f64 {
    a.iter().zip(b).map(|(x, y)| x.min(*y)).sum::<f64>() * 100.
}

pub(crate) fn scores(samples: &[Palette], anchor: &Palette) -> [f64; 3] {
    let (people, places) = samples.split_at(6);
    let cross = people
        .iter()
        .flat_map(|person| places.iter().map(move |place| overlap(person, place)));
    let repeat = samples
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| overlap(&pair[0], &pair[1]));
    let source = samples.iter().map(|s| overlap(s, anchor));
    [
        cross.sum::<f64>() / 36.,
        repeat.sum::<f64>() / 6.,
        source.sum::<f64>() / 12.,
    ]
}

pub(super) fn summary(root: &Path, snapshot: &Snapshot) -> Result<String> {
    let palettes = snapshot
        .jobs
        .iter()
        .map(|job| palette(&root.join(super::png(&snapshot.project.id, job))))
        .collect::<Result<Vec<_>>>()?;
    let baseline = scores(&palettes[..12], &palettes[12]);
    let styled = scores(&palettes[13..], &palettes[12]);
    let mut html = String::new();
    for (i, label) in [
        "캐릭터와 배경 사이 · 36쌍",
        "같은 소재의 두 시드 · 6쌍",
        "기준 정물화와 각 결과 · 12쌍",
    ]
    .iter()
    .enumerate()
    {
        println!("{label} · {:.1}% → {:.1}%", baseline[i], styled[i]);
        writeln!(
            html,
            "<tr><th scope=\"row\">{label}</th><td>{:.1}%</td><td>{:.1}%</td></tr>",
            baseline[i], styled[i]
        )?;
    }
    Ok(html)
}
