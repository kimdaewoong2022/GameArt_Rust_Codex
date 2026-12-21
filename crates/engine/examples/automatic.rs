//! Isolated automatic character run. Supply authorized front-view PNGs.
mod support;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, import_reference};
use image::RgbImage;
use serde_json::json;
use std::{fs, path::PathBuf};
use uuid::Uuid;

fn silhouette(im: &RgbImage) -> Result<(u32, u32, u32)> {
    let (w, h) = im.dimensions();
    let bg = im.get_pixel(0, 0);
    let mut rows = im.rows().enumerate().filter(|(_, row)| {
        row.clone()
            .filter(|p| (0..3).any(|i| p[i].abs_diff(bg[i]) > 55))
            .take(8)
            .count()
            == 8
    });
    let top = rows.next().context("empty background")?.0 as u32;
    let bottom = rows.next_back().context("no full body")?.0 as u32;
    let height = bottom - top;
    ensure!(height > h / 3, "small silhouette");
    let mut xs: Vec<_> = im
        .enumerate_pixels()
        .filter(|(x, y, p)| {
            *y >= top
                && *y < top + height / 6
                && *x > w / 3
                && *x < w * 2 / 3
                && (0..3).any(|i| p[i].abs_diff(bg[i]) > 55)
        })
        .map(|(x, _, _)| x)
        .collect();
    ensure!(!xs.is_empty(), "head not centered");
    let mid = xs.len() / 2;
    Ok((top, height, *xs.select_nth_unstable(mid).1))
}
fn main() -> Result<()> {
    let paths = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    ensure!(!paths.is_empty(), "provide authorized front PNGs");
    let root = std::env::current_dir()?
        .join(".local/automatic")
        .join(Uuid::new_v4().to_string());
    fs::create_dir_all(&root)?;
    println!("{}", root.display());
    let engine = Engine::open(&root)?;
    let status = engine.diagnose(engine.settings())?;
    ensure!(status.edit_ready && status.ready);
    let db = &engine.studio;
    for path in paths {
        let pid=db.create_project(serde_json::from_value(json!({"name":format!("QA {}",Uuid::new_v4()),"genre":"adventure","aspect":"16:9","style":{"palette":"natural","line":"ink","detail":"paper","lighting":"soft","exclusions":"logos"}}))?)?.id;
        ensure!(fs::metadata(&path)?.len() <= 16 * 1024 * 1024);
        let source = import_reference(
            db,
            &pid,
            "front.png",
            &STANDARD.encode(fs::read(path)?),
            true,
        )?;
        let im = image::open(db.reference_path(&pid, &source.id)?)?.into_rgb8();
        let (w, h) = im.dimensions();
        ensure!(w < h && w >= 256);
        let (top, height, cx) = silhouette(&im)?;
        let size = (height * 37 / 100).clamp(128, w);
        let x = cx.saturating_sub(size / 2).min(w - size);
        let y = top.saturating_sub(size / 12).min(h - size);
        let rgb = im.get_pixel(cx, top + height / 3);
        let prompt = format!(
            "Preserve the character's exact clothing, neckline, trim, silhouette and gear. Match the chest color #{:02x}{:02x}{:02x}. Keep every weapon and accessory attached to the same anatomical side.",
            rgb[0], rgb[1], rgb[2]
        );
        println!("PROJECT {pid} crop={x},{y},{size} {prompt}");
        let frame = image::imageops::resize(
            &image::imageops::crop_imm(&im, x, y, size, size).to_image(),
            1024,
            1024,
            image::imageops::FilterType::Lanczos3,
        );
        for (index, view) in [
            "Full-body front view, facing the viewer.",
            "Full-body profile showing the character's own left side.",
            "Full-body rear view, facing away from the viewer.",
            "Head and shoulders portrait with a gentle smile.",
            "Head and shoulders portrait with a surprised expression.",
            "Head and shoulders portrait with a serious frown.",
        ]
        .iter()
        .enumerate()
        {
            for attempt in 0..2 {
                let face = index >= 3;
                let (ow, oh) = if face { (1024, 1024) } else { (832, 1216) };
                let mut b = json!({"width":ow,"height":oh,"views":[view],"seeds":[(8302+attempt).to_string()],"referenceId":source.id,"mirrorRear":index==2,"prompt":if face {"Keep this exact framing and change only the expression."}else{&prompt}});
                if face {
                    b["portraitCrop"] = json!({"x":x,"y":y,"size":size});
                    b["faceMask"] = json!({"cx":500,"cy":390,"rx":175,"ry":188});
                }
                let job = support::generate(&engine, &pid, b)?.remove(0);
                let out = image::open(db.image_path(&pid, &job.id)?)?.into_rgb8();
                let pass = if face {
                    let mut changed = 0;
                    for (i, j, p) in out.enumerate_pixels() {
                        let r = ((i as f64 + 0.5) / 1024. - 0.5).powi(2) / 0.175f64.powi(2)
                            + ((j as f64 + 0.5) / 1024. - 0.39).powi(2) / 0.188f64.powi(2);
                        let q = frame.get_pixel(i, j);
                        if r >= 1. {
                            ensure!(p == q)
                        } else if (0..3).any(|k| p[k].abs_diff(q[k]) > 40) {
                            changed += 1;
                        }
                    }
                    changed > 1500
                } else {
                    silhouette(&out).is_ok_and(|(t, l, _)| {
                        t.abs_diff(top * oh / h) < oh / 20 && l.abs_diff(height * oh / h) < oh / 20
                    })
                };
                println!("QC attempt={attempt} pass={pass}");
                if pass {
                    break;
                }
            }
        }
    }
    Ok(())
}
