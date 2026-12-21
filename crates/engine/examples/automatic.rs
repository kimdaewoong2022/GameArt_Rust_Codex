//! Isolated automatic character run. Supply authorized front-view PNGs.
mod support;
use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_engine::{Engine, import_reference};

use serde_json::json;
use std::{fs, path::PathBuf};
use uuid::Uuid;

use gameart_engine::automatic::{plan, props, silhouette};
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
        let (top, height, _) = silhouette(&im)?;
        let batches = plan(db, &pid, &source.id, 1, 8302)?;
        let crop = batches[1].portrait_crop.unwrap();
        let (x, y, size) = (crop.x, crop.y, crop.size);
        let gear = props(&im)?;
        println!("PROJECT {pid} crop={x},{y},{size} gear={gear:?}");
        let frame = image::imageops::resize(
            &image::imageops::crop_imm(&im, x, y, size, size).to_image(),
            1024,
            1024,
            image::imageops::FilterType::Lanczos3,
        );
        for (group, batch) in batches.iter().enumerate() {
            for view in &batch.views {
                let face = group == 1;
                let oh = batch.height;
                for attempt in 0..2 {
                    let mut b = serde_json::to_value(batch)?;
                    b["views"] = json!([view]);
                    b["seeds"] = json!([(8302 + attempt).to_string()]);
                    if !gameart_studio::is_rear_view(view) {
                        b["mirrorRear"] = json!(false);
                        b.as_object_mut().unwrap().remove("rearPatches");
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
                            t.abs_diff(top * oh / h) < oh / 20
                                && l.abs_diff(height * oh / h) < oh / 20
                        })
                    };
                    let pass = pass
                        && (!gameart_studio::is_rear_view(view)
                            || gear.len() != 1
                            || props(&out)?.len() == 1);
                    println!("QC attempt={attempt} pass={pass}");
                    if pass {
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}
