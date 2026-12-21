use anyhow::{Context, Result, ensure};
use gameart_studio::{Batch, Studio};
use image::RgbImage;
use serde_json::json;
use uuid::Uuid;

pub(crate) fn assess(
    studio: &Studio,
    pid: &str,
    j: &gameart_studio::Job,
) -> Result<Option<&'static str>> {
    use image::imageops;
    let (source, bytes) = crate::reference::checked(
        studio,
        pid,
        j.reference_id.as_deref().context("기준본 누락")?,
    )?;
    crate::graph::validate_transform(j, source.width, source.height)?;
    let im = crate::reference::normalize(&bytes)?;
    ensure!(im.dimensions() == (source.width, source.height));
    let out = crate::media::decode(&crate::media::checked(studio, pid, j)?, j)?.into_rgb8();
    let (w, h) = out.dimensions();
    if let Some(mask) = j.face_mask {
        let crop = j.portrait_crop.context("얼굴 영역 누락")?;
        let region = imageops::crop_imm(&im, crop.x, crop.y, crop.size, crop.size);
        let frame = imageops::resize(&*region, w, h, imageops::FilterType::Lanczos3);
        let axis = |pos: u32, side: u32, center: u32, radius: u32| {
            ((pos as f64 + 0.5) * 1000. / side as f64 - center as f64) / radius as f64
        };
        let mut changed = 0;
        for (x, y, p) in out.enumerate_pixels() {
            let q = frame.get_pixel(x, y);
            if axis(x, w, mask.cx, mask.rx).powi(2) + axis(y, h, mask.cy, mask.ry).powi(2) >= 1. {
                if p != q {
                    return Ok(Some("얼굴 밖 보호 영역 변경"));
                }
            } else if (0..3).any(|k| p[k].abs_diff(q[k]) > 40) {
                changed += 1;
            }
        }
        if changed <= 1500 {
            return Ok(Some("얼굴 변화 부족"));
        }
    } else {
        let (top, height, _) = silhouette(&im)?;
        if !silhouette(&out).is_ok_and(|(t, l, _)| {
            t.abs_diff(top * h / im.height()) < h / 20
                && l.abs_diff(height * h / im.height()) < h / 20
        }) {
            return Ok(Some("전신 위치 또는 크기 차이"));
        }
        if j.mirror_rear
            && let [a] = props(&im)?.as_slice()
        {
            let found = props(&out)?;
            let [b] = found.as_slice() else {
                return Ok(Some("후면 장비 수 차이"));
            };
            if (a.x * 2 + a.w < 1000) == (b.x * 2 + b.w < 1000) {
                return Ok(Some("후면 장비 좌우 불일치"));
            }
        }
    }
    Ok(None)
}

pub fn silhouette(im: &RgbImage) -> Result<(u32, u32, u32)> {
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

// An isolated tall prop beside the head, separated from the torso by paper.
pub fn props(im: &RgbImage) -> Result<Vec<gameart_studio::RearPatch>> {
    let (top, height, _) = silhouette(im)?;
    let (w, h) = im.dimensions();
    let bg = im.get_pixel(0, 0);
    let mut result = vec![];
    for right in [false, true] {
        let mut hits = vec![];
        for y in top..top + height * 28 / 100 {
            let row: Vec<_> = (0..w / 2)
                .filter(|&i| {
                    let p = im.get_pixel(if right { w - 1 - i } else { i }, y);
                    (0..3).any(|j| p[j].abs_diff(bg[j]) > 55)
                })
                .collect();
            if let Some((&first, &last)) = row.first().zip(row.last())
                && first < w * 32 / 100
                && last > w * 41 / 100
                && let Some(gap) = row.windows(2).find(|g| g[1] - g[0] > w / 20)
                && gap[0] < w * 39 / 100
            {
                hits.push((first, gap[0], y));
            }
        }
        if hits.len() as u32 > height * 17 / 100 {
            let a = hits
                .iter()
                .map(|p| p.0)
                .min()
                .unwrap()
                .saturating_sub(w / 60);
            let b = hits.iter().map(|p| p.1).max().unwrap() + w / 60;
            let y = top.saturating_sub(h / 30);
            let patch = gameart_studio::RearPatch {
                x: if right { w - b } else { a } * 1000 / w,
                y: y * 1000 / h,
                w: (b - a) * 1000 / w,
                h: (hits.last().unwrap().2 - y) * 1000 / h,
            };
            if patch.valid() {
                result.push(patch);
            }
        }
    }
    Ok(result)
}

pub fn plan(studio: &Studio, pid: &str, rid: &str, version: u32, seed: u64) -> Result<Vec<Batch>> {
    let (source, bytes) = crate::reference::checked(studio, pid, rid)?;
    let inherited = source
        .parent_job_id
        .as_deref()
        .map(|id| studio.job(pid, id))
        .transpose()?
        .map(|j| j.locks)
        .unwrap_or_default();
    let im = crate::reference::normalize(&bytes)?;
    let (w, h) = im.dimensions();
    ensure!(w < h && w >= 256, "세로 전신 기준본을 선택하세요.");
    let (top, height, cx) = silhouette(&im)?;
    let size = (height * 37 / 100).clamp(128, w);
    let x = cx.saturating_sub(size / 2).min(w - size);
    let y = top.saturating_sub(size / 12).min(h - size);
    let rgb = im.get_pixel(cx, top + height / 3);
    let prompt = format!(
        "Preserve the character's exact clothing, neckline, trim, silhouette and gear. Match the chest color #{:02x}{:02x}{:02x}. Keep every weapon and accessory attached to the same anatomical side.",
        rgb[0], rgb[1], rgb[2]
    );

    let gear = props(&im)?;
    let mut batches = Vec::new();
    for face in [false, true] {
        let views = [
            "Full-body front view, facing the viewer.",
            "Full-body profile showing the character's own left side.",
            "Full-body rear view, facing away from the viewer.",
            "Head and shoulders portrait with a gentle smile.",
            "Head and shoulders portrait with a surprised expression.",
            "Head and shoulders portrait with a serious frown.",
        ];
        let (ow, oh) = if face { (1024, 1024) } else { (832, 1216) };
        let mut b = json!({"batchId":Uuid::new_v4().to_string(),"version":version,"kind":"character","mode":"real","excluded":[],"width":ow,"height":oh,"views":if face {&views[3..]}else{&views[..3]},"seeds":[seed.to_string()],"referenceId":rid,"mirrorRear":!face,"prompt":if face {"Keep this exact framing and change only the expression."}else{&prompt}});
        if face {
            b["portraitCrop"] = json!({"x":x,"y":y,"size":size});
            b["faceMask"] = json!({"cx":500,"cy":390,"rx":175,"ry":188});
        } else if let [prop] = gear.as_slice() {
            if !inherited.contains_key("weapon") && !inherited.contains_key("weaponSide") {
                b["locks"] = json!({"weapon":"one tall staff with the exact same head and shaft","weaponSide":if prop.x<500 {"right hand"} else {"left hand"}});
            }
            if gameart_studio::rear_aspect_fits(w, h, ow, oh) {
                b["rearPatches"] = json!(gear);
            }
        }
        let batch = serde_json::from_value(b)?;
        studio.preview(pid, &batch)?;
        batches.push(batch);
    }
    Ok(batches)
}

#[test]
fn separate_props_include_tips_above_head_and_detect_duplicates() {
    let mut im = RgbImage::from_pixel(400, 600, image::Rgb([249; 3]));
    for y in 75..550 {
        for x in 155..245 {
            im.put_pixel(x, y, image::Rgb([30; 3]));
        }
    }
    assert!(props(&im).unwrap().is_empty());
    for (i, x) in [75, 312].into_iter().enumerate() {
        for y in 50..550 {
            for u in x..x + 12 {
                im.put_pixel(u, y, image::Rgb([25; 3]));
            }
        }
        let regions = props(&im).unwrap();
        assert_eq!(regions.len(), i + 1);
        assert!(regions[i].y < 80);
        assert_eq!(regions[i].x > 500, i == 1);
    }
}
