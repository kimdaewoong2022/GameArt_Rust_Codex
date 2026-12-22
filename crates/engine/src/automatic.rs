use anyhow::{Context, Result, ensure};
use gameart_studio::{Batch, FaceMask, Studio};
use image::{RgbImage, imageops};
use serde_json::json;
use uuid::Uuid;
#[path = "automatic_belt.rs"]
mod belt;
#[path = "automatic_eyewear.rs"]
mod eyewear;
#[path = "automatic_front.rs"]
mod front;
#[path = "automatic_hair.rs"]
mod hair;
#[path = "automatic_hat.rs"]
mod hat;
#[path = "automatic_portrait.rs"]
mod portrait;
#[path = "automatic_shield.rs"]
mod shield;

// Keep the same minimum changed area as a fraction of the 1024² portrait.
fn portrait_limit(image: &RgbImage, pixels_at_1024: usize) -> usize {
    pixels_at_1024 * image.width() as usize * image.height() as usize / (1024 * 1024)
}

fn editable(mask: FaceMask, x: u32, y: u32, w: u32, h: u32) -> bool {
    let axis = |pos: u32, side: u32, center: u32, radius: u32| {
        ((pos as f64 + 0.5) * 1000. / side as f64 - center as f64) / radius as f64
    };
    axis(x, w, mask.cx, mask.rx).powi(2) + axis(y, h, mask.cy, mask.ry).powi(2) < 1.
}

// A reduced retry can have a different size from a previously accepted sibling.
// Compare on the smaller grid and exclude resampling noise outside the face.
fn same_expression(a: &RgbImage, b: &RgbImage, mask: FaceMask) -> bool {
    let (small, large) = if a.width() <= b.width() {
        (a, b)
    } else {
        (b, a)
    };
    let (w, h) = small.dimensions();
    let resized;
    let other = if small.dimensions() == large.dimensions() {
        large
    } else {
        resized = imageops::resize(large, w, h, imageops::FilterType::Lanczos3);
        &resized
    };
    let limit = portrait_limit(small, 500);
    small
        .enumerate_pixels()
        .zip(other.pixels())
        .filter(|((x, y, p), q)| {
            (0..3).any(|i| p[i].abs_diff(q[i]) > 40) && editable(mask, *x, *y, w, h)
        })
        .take(limit + 1)
        .count()
        <= limit
}

#[test]
fn portrait_differences_ignore_noise_but_keep_small_expression_changes() {
    let mask = FaceMask {
        cx: 500,
        cy: 500,
        rx: 175,
        ry: 188,
    };
    let a = RgbImage::from_pixel(1024, 1024, image::Rgb([170; 3]));
    for size in [1024, 768, 512] {
        let mut b = RgbImage::from_pixel(size, size, image::Rgb([172; 3]));
        assert!(same_expression(&a, &b, mask));
        for y in size * 450 / 1024..size * 460 / 1024 {
            for x in size * 480 / 1024..size * 546 / 1024 {
                b.put_pixel(x, y, image::Rgb([45; 3]));
            }
        }
        assert!(!same_expression(&b, &a, mask));
    }
}

/// Inspect a saved automatic cut without scheduling a retry. The caller decides
/// whether a failed check requires manual review or another generation.
pub fn assess(studio: &Studio, pid: &str, j: &gameart_studio::Job) -> Result<Option<&'static str>> {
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
        let mut changed = 0;
        for (x, y, p) in out.enumerate_pixels() {
            let q = frame.get_pixel(x, y);
            if !editable(mask, x, y, w, h) {
                if p != q {
                    return Ok(Some("얼굴 밖 보호 영역 변경"));
                }
            } else if (0..3).any(|k| p[k].abs_diff(q[k]) > 40) {
                changed += 1;
            }
        }
        if changed <= portrait_limit(&out, 1500) {
            return Ok(Some("얼굴 변화 부족"));
        }
        if eyewear::extra_rim(&frame, &out, mask) && eyewear::mouth_mask(&im, crop) == Some(mask) {
            return Ok(Some("고글 아래 테두리 중복 확인 필요"));
        }
        if portrait::missing_outline(&frame, &out, *im.get_pixel(0, 0)) {
            return Ok(Some("표정 편집으로 인한 얼굴·머리 윤곽 손실 확인 필요"));
        }
        for peer in studio.checked_siblings(pid, &j.id)? {
            if peer.face_mask != Some(mask)
                || peer.portrait_crop != Some(crop)
                || peer.reference_id != j.reference_id
            {
                continue;
            }
            let bytes = crate::media::checked(studio, pid, &peer)?;
            let other = crate::media::decode(&bytes, &peer)?.into_rgb8();
            if same_expression(&out, &other, mask) {
                return Ok(Some("다른 표정과 얼굴 변화가 거의 동일함"));
            }
        }
    } else {
        let (top, height, cx) = silhouette(&im)?;
        let Ok((y, len, out_cx)) = silhouette(&out) else {
            return Ok(Some("전신 윤곽 확인 필요"));
        };
        if y.abs_diff(top * h / im.height()) >= h / 20
            || len.abs_diff(height * h / im.height()) >= h / 20
        {
            return Ok(Some("전신 위치 또는 크기 차이"));
        }
        // The left profile may hide a weapon carried in the far (right) hand.
        let profile = j.view.contains("profile");
        if j.mirror_rear
            && hair::silver_share(&im, top, height, cx) >= 55
            && hair::silver_share(&out, y, len, out_cx) < 5
        {
            return Ok(Some("후면의 은색 머리 또는 머리 장식 색상 확인 필요"));
        }
        if let Some(item) = shield::detect(&im)
            && !item.visible(&out, profile, j.mirror_rear)
        {
            return Ok(Some("방패 위치·색상 또는 금색 장식 확인 필요"));
        }
        if profile || j.mirror_rear {
            let delta = front::turn_delta(&im, &out);
            // A profile normally has a markedly narrower silhouette. Back
            // views can share most of the silhouette with the original.
            if profile && delta < 300 {
                return Ok(Some("측면이 정면 기준본과 지나치게 유사함"));
            }
            if j.mirror_rear && delta < 100 {
                return Ok(Some("후면이 정면 기준본과 지나치게 유사함"));
            }
        }
        if let Some(tie) = hair::detect(&im, top, height)
            && !tie.visible(&out, y, len)
        {
            return Ok(Some("머리끈 색상 또는 위치 확인 필요"));
        }
        if !profile && let Some(expected) = belt::detect(&im, top, height) {
            let actual = expected.detect_output(&out, y, len, j.mirror_rear);
            if !expected.matches(actual, j.mirror_rear) {
                return Ok(Some("허리 장비 색상·개수·방향 확인 필요"));
            }
            if expected.gold_pair(&im, top, height)
                && !actual.is_some_and(|pair| pair.gold_pair(&out, y, len))
            {
                return Ok(Some("양쪽 허리 장비의 금색 잠금장치 확인 필요"));
            }
            let mut cases = belt::thigh_cases(&im, top, height);
            if expected.opposite_case(cases).is_some() {
                if j.mirror_rear {
                    cases.reverse();
                }
                if belt::thigh_cases(&out, y, len) != cases {
                    return Ok(Some("허벅지 장비 수 또는 방향 확인 필요"));
                }
            }
        }
        if !profile && !j.mirror_rear && front::difference(&im, &out) >= 16 {
            return Ok(Some("정면 의상·장비 색상 또는 위치 차이"));
        }
        if let Some(a) = lowered(&im, top, height)
            && (!profile || a.patch.x >= 500)
        {
            let Some(b) = lowered(&out, y, len) else {
                return Ok(Some("하단 무기 형태 확인 필요"));
            };
            if profile && a.grip && !b.grip {
                return Ok(Some("측면 손과 자루의 연결 확인 필요"));
            }
            let changed_side = (a.patch.x < 500) != (b.patch.x < 500);
            if !profile && changed_side != j.mirror_rear {
                return Ok(Some("하단 무기 좌우 불일치"));
            }
        }
        if let [a] = isolated_props(&im, top, height).as_slice() {
            let elevated = elevated_tip(a, top, im.height());
            if !j.mirror_rear && !elevated {
                return Ok(None);
            }
            let found = isolated_props(&out, y, len);
            let [b] = found.as_slice() else {
                return Ok(Some("긴 장비 수 또는 위치 차이"));
            };
            if profile
                && extra_shaft(&out, y, len, b.x < 500)
                && !extra_shaft(&im, top, height, a.x < 500)
            {
                return Ok(Some("지팡이 반대편에 추가 자루가 있는지 확인 필요"));
            }
            let swapped = (a.x * 2 + a.w < 1000) != (b.x * 2 + b.w < 1000);
            if !profile && swapped != j.mirror_rear {
                return Ok(Some("긴 장비 좌우 불일치"));
            }
            if elevated && (a.y.abs_diff(b.y) > 45 || a.w.abs_diff(b.w) > 60) {
                return Ok(Some("긴 장비 끝 높이 또는 너비 차이"));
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
    let first = rows.next().context("empty background")?.0 as u32;
    let bottom = rows.next_back().context("no full body")?.0 as u32;
    // An isolated spear or staff may begin well above the hair. Anchor
    // proportions to the central figure, retaining the tip in props().
    let top = (first..bottom)
        .find(|&y| {
            (w / 3..w * 2 / 3)
                .filter(|&x| {
                    let p = im.get_pixel(x, y);
                    (0..3).any(|i| p[i].abs_diff(bg[i]) > 55)
                })
                .take(8)
                .count()
                == 8
        })
        .context("head not centered")?;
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
    Ok(isolated_props(im, top, height))
}

fn elevated_tip(p: &gameart_studio::RearPatch, top: u32, h: u32) -> bool {
    p.y + 100 < top * 1000 / h
}

// A second diagonal shaft may emerge from the skirt on the side opposite
// an upright staff. Track a narrow, isolated stroke sloping outwards.
fn extra_shaft(im: &RgbImage, top: u32, height: u32, right: bool) -> bool {
    let w = im.width();
    let bg = im.get_pixel(0, 0);
    let mut run = 0;
    let mut previous = 0;
    let mut first = 0;
    for step in 92..168 {
        let y = top + height * step / 200;
        let mut ink = (0..w / 2).filter(|&i| {
            let p = im.get_pixel(if right { w - 1 - i } else { i }, y);
            (0..3).any(|k| p[k].abs_diff(bg[k]) > 55)
        });
        let Some(start) = ink.next() else {
            run = 0;
            continue;
        };
        let mut end = start;
        let gap = ink.any(|i| {
            if i - end > w / 40 {
                return true;
            }
            end = i;
            false
        });
        if !gap || start > w * 39 / 100 || !(w / 100..=w / 12).contains(&(end - start + 1)) {
            run = 0;
            continue;
        }
        let center = (start + end) / 2;
        if run == 0 || center > previous + 1 || previous > center + w / 30 {
            first = center;
            run = 0;
        }
        run += 1;
        previous = center;
        if run >= 12 && first > center + w / 7 {
            return true;
        }
    }
    false
}

#[test]
fn diagonal_second_shaft_is_distinct_from_a_vertical_staff_or_short_trim() {
    let sample = |slope: u32, length: u32| {
        RgbImage::from_fn(400, 600, |x, y| {
            let edge = 150 - slope * y.saturating_sub(340).min(45);
            if (160..240).contains(&x)
                || ((340..340 + length).contains(&y) && (edge..edge + 12).contains(&x))
            {
                image::Rgb([46; 3])
            } else {
                image::Rgb([245; 3])
            }
        })
    };
    let shaft = sample(2, 45);
    assert!(extra_shaft(&shaft, 0, 600, false));
    assert!(!extra_shaft(&shaft, 0, 600, true));
    assert!(extra_shaft(
        &image::imageops::flip_horizontal(&shaft),
        0,
        600,
        true
    ));
    assert!(!extra_shaft(&sample(0, 45), 0, 600, false));
    assert!(!extra_shaft(&sample(2, 25), 0, 600, false));
}

fn isolated_props(im: &RgbImage, top: u32, height: u32) -> Vec<gameart_studio::RearPatch> {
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
            // Include the wider blade or crystal above the first row where
            // both the shaft and head were visible.
            let mut tip = top;
            for y in 0..top {
                let mut edge = (0..w / 3).filter(|&i| {
                    let p = im.get_pixel(if right { w - 1 - i } else { i }, y);
                    (0..3).any(|j| p[j].abs_diff(bg[j]) > 55)
                });
                if let Some((first, last)) = edge.next().zip(edge.next_back()) {
                    tip = tip.min(y);
                    hits.push((first, last, y));
                }
            }
            let a = hits
                .iter()
                .map(|p| p.0)
                .min()
                .unwrap()
                .saturating_sub(w / 60);
            let b = hits.iter().map(|p| p.1).max().unwrap() + w / 60;
            let y = tip.saturating_sub(h / 30);
            let patch = gameart_studio::RearPatch {
                x: if right { w - b } else { a } * 1000 / w,
                y: y * 1000 / h,
                w: (b - a) * 1000 / w,
                h: (hits.iter().map(|p| p.2).max().unwrap() - y) * 1000 / h,
            };
            if patch.valid() {
                result.push(patch);
            }
        }
    }
    result
}

// Look inwards from the paper edge. A lowered weapon has a narrow shaft
// separated from the legs and a much wider head by the boot.
#[derive(Clone, Copy)]
struct LowerWeapon {
    patch: gameart_studio::RearPatch,
    grip: bool,
}

fn lowered(im: &RgbImage, top: u32, height: u32) -> Option<LowerWeapon> {
    let (w, h) = im.dimensions();
    let bg = im.get_pixel(0, 0);
    let mut found = None;
    for right in [false, true] {
        let span = |pct: u32| {
            let y = top + height * pct / 100;
            let mut ink = (0..w / 2).filter(|&i| {
                let p = im.get_pixel(if right { w - 1 - i } else { i }, y);
                (0..3).any(|k| p[k].abs_diff(bg[k]) > 55)
            });
            let a = ink.next()?;
            let mut b = a;
            for x in ink {
                if x - b > w / 50 {
                    return Some((a, b + 1));
                }
                b = x;
            }
            None
        };
        let shaft: Vec<_> = (68..82)
            .filter_map(span)
            .filter(|&(a, b)| b < w * 35 / 100 && (w / 80..=w / 18).contains(&(b - a)))
            .collect();
        if shaft.len() < 11 {
            continue;
        }
        let head: Vec<_> = (87..98)
            .filter_map(span)
            .filter(|&(a, b)| b < w * 36 / 100 && b - a > w / 11)
            .collect();
        if head.len() < 5 {
            continue;
        }
        let a = head.iter().map(|p| p.0).min()?.saturating_sub(w / 60);
        let b = head.iter().chain(&shaft).map(|p| p.1).max()? + w / 60;
        let y = top + height * 71 / 100;
        let patch = gameart_studio::RearPatch {
            x: if right { w - b } else { a } * 1000 / w,
            y: y * 1000 / h,
            w: (b - a) * 1000 / w,
            h: ((top + height + h / 40).min(h) - y) * 1000 / h,
        };
        if found.is_some() || !patch.valid() {
            return None;
        }
        // Extrapolate the shaft to thigh height. Compare only when the source
        // shows a light warm hand there. Gloves and other palettes are inconclusive.
        let grip = match (span(69), span(80)) {
            (Some((a, b)), Some((c, d))) => {
                let u = (a + b) as i64 / 2;
                let v = (c + d) as i64 / 2;
                let mut count = 0;
                for pct in 52..=59 {
                    let center = (u + (u - v) * (69 - pct) / 11).clamp(0, w as i64 - 1) as u32;
                    let y = top + height * pct as u32 / 100;
                    for i in center.saturating_sub(w / 24)..(center + w / 24).min(w) {
                        let [r, g, b] = im.get_pixel(if right { w - 1 - i } else { i }, y).0;
                        if r > 190 && b > 103 && r.saturating_sub(g) > 18 && g.saturating_sub(b) > 5
                        {
                            count += 1;
                        }
                    }
                }
                count > w / 16
            }
            _ => false,
        };
        found = Some(LowerWeapon { patch, grip });
    }
    found
}

// Only specialise a broad low head when it has a sizeable grey blade.
fn metallic_head(im: &RgbImage, patch: gameart_studio::RearPatch) -> bool {
    let (w, h) = im.dimensions();
    let x = patch.x * w / 1000;
    let y = (patch.y + patch.h / 2) * h / 1000;
    let width = patch.w * w / 1000;
    let height = patch.h * h / 2000;
    let grey = (y..y + height)
        .flat_map(|row| (x..x + width).map(move |col| im.get_pixel(col, row)))
        .filter(|p| {
            let [r, g, b] = p.0;
            (70..=205).contains(&g) && r.abs_diff(g) < 22 && b.abs_diff(g) < 22
        })
        .count();
    grey > 0 && grey * 5 > width as usize * height as usize
}

pub fn plan(studio: &Studio, pid: &str, rid: &str, version: u32, seed: u64) -> Result<Vec<Batch>> {
    plan_with_memory(studio, pid, rid, version, seed, false)
}

pub fn plan_with_memory(
    studio: &Studio,
    pid: &str,
    rid: &str,
    version: u32,
    seed: u64,
    low_memory: bool,
) -> Result<Vec<Batch>> {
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
    let gear = isolated_props(&im, top, height);
    // Leave a sliver of a raised weapon or tassel out of the portrait edge.
    let elevated = gear.iter().any(|p| elevated_tip(p, top, h));
    let wide_staff = matches!(gear.as_slice(),[p] if elevated && p.w>=180)
        && !inherited.contains_key("weapon")
        && !inherited.contains_key("weaponSide");
    let size = (height * if elevated { 34 } else { 37 } / 100).clamp(128, w);
    let x = cx.saturating_sub(size / 2).min(w - size);
    let y = top.saturating_sub(size / 12).min(h - size);
    let rgb = im.get_pixel(cx, top + height / 3);
    let low = lowered(&im, top, height).map(|v| v.patch);
    let waist = belt::detect(&im, top, height);
    let tie = hair::detect(&im, top, height);
    let shield = shield::detect(&im).filter(|_| !inherited.contains_key("equipment"));
    // Mentioning a weapon on an unarmed reference can add a sword.
    let prompt = if gear.is_empty()
        && low.is_none()
        && waist.is_none()
        && !inherited.contains_key("weapon")
        && !inherited.contains_key("weaponSide")
    {
        "Preserve the exact character, outfit, trim and silhouette. Keep both hands and every visible detail as shown in the reference.".to_owned()
    } else {
        format!(
            "Preserve the character's exact clothing, neckline, trim, silhouette and gear. Match the chest color #{:02x}{:02x}{:02x}. Keep every weapon and accessory attached to the same anatomical side.",
            rgb[0], rgb[1], rgb[2]
        )
    };
    let mut batches = Vec::new();
    for face in [false, true] {
        let mut lower_axe = false;
        let mut hair_rear = None;
        let mut pouch = None;
        let views = gameart_studio::CHARACTER_VIEWS;
        // Both profiles preserve the body aspect ratio for protected rear patches.
        // Crops and masks always refer to the original reference, never a downscale.
        let (ow, oh) = match (low_memory, face) {
            (false, false) => (832, 1216),
            (false, true) => (1024, 1024),
            (true, false) => (624, 912),
            (true, true) => (768, 768),
        };
        let mut b = json!({
            "batchId":Uuid::new_v4().to_string(), "version":version, "kind":"character", "mode":"real",
            "projectStyle":true, "lowMemory": low_memory, "excluded":[], "width":ow, "height":oh,
            "views":if face {&views[3..]}else{&views[..3]}, "seeds":[seed.to_string()],
            "referenceId":rid, "mirrorRear":!face,
            "prompt":if face {"Keep this exact framing and change only the expression."}else{&prompt}
        });
        if face {
            let crop = gameart_studio::PortraitCrop { x, y, size };
            let mask = if let Some(mask) = eyewear::mouth_mask(&im, crop) {
                // Naming the already protected goggles can draw a second
                // pair of frames inside the editable cheeks.
                b["prompt"] = json!(
                    "Only change the shape of the mouth. Keep the same face, small nose and chin in exactly the same position. Preserve all other pixels."
                );
                mask
            } else if let Some(mask) = hat::crest(&im, top, height, crop) {
                b["prompt"] = json!(
                    "Keep the exact ornament above the head and the same framing. Change only the expression below the ornament."
                );
                mask
            } else if let Some(mask) = hat::mask(&im, top, height, crop) {
                b["prompt"] = json!(
                    "Keep the exact hat, brim and framing. Change only the expression of the face under the hat."
                );
                mask
            } else {
                portrait::face_region(&im, crop)
            };
            let (crop, mask) = portrait::frame_portrait(crop, mask, &gear, w);
            b["portraitCrop"] = json!(crop);
            b["faceMask"] = json!(mask);
        } else if let [prop] = gear.as_slice() {
            if !inherited.contains_key("weapon") && !inherited.contains_key("weaponSide") {
                b["locks"] = json!({"weapon":"one tall staff with the exact same head and shaft","weaponSide":if prop.x<500 {"right hand"} else {"left hand"}});
            }
            if gameart_studio::rear_aspect_fits(w, h, ow, oh) {
                b["rearPatches"] = json!(gear);
            }
        }
        if !face
            && gear.is_empty()
            && let Some(prop) = low
            && !inherited.contains_key("weapon")
            && !inherited.contains_key("weaponSide")
        {
            let axe = metallic_head(&im, prop);
            let weapon = if axe {
                let mut instruction = String::from(
                    "Keep the exact same character, face, hairstyle, outfit, colors and equipment attachment points.",
                );
                if studio.style_at(pid, version)?.style_reference_id.is_none() {
                    instruction.push_str(" Preserve the original illustration style.");
                }
                b["prompt"] = json!(instruction);
                "one long wooden battle axe with a broad blade pointing DOWN next to the boot, handle held at thigh level"
            } else {
                "one long-handled weapon with the same broad blade pointing DOWN next to the boot, handle held at thigh level in the foreground fist, other hand empty"
            };
            b["locks"] = json!({"weapon":weapon,"weaponSide":if prop.x<500 {"right hand"} else {"left hand"}});
            lower_axe = axe && prop.x >= 500;
            if gameart_studio::rear_aspect_fits(w, h, ow, oh) {
                b["rearPatches"] = json!([prop]);
            }
        }
        if !face
            && !inherited.contains_key("equipment")
            && !inherited.contains_key("orientation")
            && let Some(item) = waist
        {
            b["locks"]["equipment"] = json!(item.prompt());
            if gear.is_empty()
                && low.is_none()
                && gameart_studio::rear_aspect_fits(w, h, ow, oh)
                && item.compact_region().is_some()
            {
                // A front-facing thumb or sleeve often crosses this region.
                // Preserve placement via the rear prompt and belt checks;
                // copying the rectangle would paste a second hand over it.
                pouch = Some(item.rear_prompt(belt::thigh_cases(&im, top, height)));
            }
        }
        if !face
            && !inherited.contains_key("hair")
            && !inherited.contains_key("headwear")
            && let Some(tie) = tie
        {
            b["locks"]["hair"] = json!(format!(
                "long high black ponytail with a thin {} tie",
                tie.name()
            ));
            hair_rear = Some(format!(
                "Show the same person from behind. The high ponytail is tied with a {} cord just like the reference. Keep the original hairstyle, clothing and equipment.",
                tie.name()
            ));
        }
        // Keep angle-specific directions separate while inheriting the same
        // equipment for every view. A heel cue on the front can add a handle.
        let shield = shield.filter(|_| !face && b["locks"]["equipment"].is_null());
        if let Some(item) = shield {
            b["locks"]["equipment"] = json!(item.equipment());
        }
        if lower_axe
            || pouch.is_some()
            || hair_rear.is_some()
            || shield.is_some()
            || (wide_staff && !face)
        {
            for view in &views[..2] {
                let mut single: Batch = serde_json::from_value(b.clone())?;
                single.batch_id = Uuid::new_v4().to_string();
                single.views = vec![view.to_string()];
                single.mirror_rear = false;
                single.rear_patches.clear();
                if wide_staff && *view == views[1] {
                    single.prompt = format!(
                        concat!(
                            "Turn the person to a strict left profile. Keep the staff upright, with its large ornamental head facing the viewer. ",
                            "Show the full width of its spreading branches, the same colors, material and outline as in the original. {}"
                        ),
                        if gear[0].x >= 500 {
                            "The near hand holds it on the LEFT edge of the image."
                        } else {
                            "Preserve the outfit and pose."
                        }
                    );
                }
                // FLUX often reads "right forearm" as viewer-right in a front view.
                if let Some(item) = shield
                    && !item.left_arm
                    && *view == views[0]
                {
                    single.locks.insert("equipment".into(),format!(
                        "one {} shield with the same golden emblem on the LEFT edge of the image, empty hand on the RIGHT edge", item.color()
                    ));
                }
                if let Some(item) = shield
                    && *view == views[1]
                    && !lower_axe
                {
                    if item.left_arm {
                        single.prompt = format!(
                            concat!(
                                "The near arm carries the large circular {} shield facing the viewer. ",
                                "The shield covers the visible forearm and hip. ",
                                "Its gold emblem is centered at belt height. Keep the original outfit and colors."
                            ),
                            item.color()
                        );
                    } else {
                        single.locks.remove("equipment");
                        single.prompt = concat!(
                            "Show the left side in strict profile. The visible left arm is relaxed with an empty hand. ",
                            "The right arm and its equipment are behind the torso. Preserve the outfit, proportions and colors."
                        ).into();
                    }
                }
                if lower_axe && *view == views[1] {
                    single.prompt = "The visible hand grips the axe. Its blade touches the ground just behind the heel.".into();
                }
                if *view == views[0]
                    && let Some((_, equipment)) = &pouch
                {
                    single.prompt = "Full length front view, retain the exact outfit and all details of this illustration.".into();
                    single.locks.insert("equipment".into(), equipment.clone());
                }
                studio.preview(pid, &single)?;
                batches.push(single);
            }
            b["views"] = json!([views[2]]);
            if let Some((prompt, equipment)) = pouch {
                b["prompt"] = json!(prompt);
                b["locks"]["equipment"] = json!(equipment);
            } else if let Some(prompt) = hair_rear {
                b["prompt"] = json!(prompt);
            }
        }
        let batch = serde_json::from_value(b)?;
        studio.preview(pid, &batch)?;
        batches.push(batch);
    }
    Ok(batches)
}

#[test]
fn elevated_tip_is_protected_but_does_not_move_the_portrait() {
    let im = RgbImage::from_fn(400, 600, |x, y| {
        if (148..252).contains(&x) && (160..560).contains(&y)
            || (65..75).contains(&x) && (60..560).contains(&y)
            || (49..91).contains(&x) && (20..61).contains(&y)
        {
            image::Rgb([28; 3])
        } else {
            image::Rgb([248; 3])
        }
    });
    let (top, height, cx) = silhouette(&im).unwrap();
    assert_eq!((top, height, cx), (160, 399, 200));
    let patches = props(&im).unwrap();
    assert_eq!(patches.len(), 1);
    let patch = patches[0];
    assert!(patch.y < 33 && patch.x < 122 && patch.x + patch.w > 227);
    assert!(patch.y + patch.h > 350);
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

#[test]
fn lowered_weapon_requires_both_a_thin_shaft_and_broad_head_on_one_side() {
    let mut im = RgbImage::from_pixel(400, 600, image::Rgb([250; 3]));
    let dark = image::Rgb([30; 3]);
    for y in 50..550 {
        for x in 140..260 {
            im.put_pixel(x, y, dark);
        }
    }
    assert!(lowered(&im, 50, 500).is_none());
    for y in 300..530 {
        for x in 330..340 {
            im.put_pixel(x, y, dark);
        }
    }
    assert!(lowered(&im, 50, 500).is_none());
    for y in 480..547 {
        for x in 305..376 {
            im.put_pixel(x, y, dark);
        }
    }
    assert!(!lowered(&im, 50, 500).unwrap().grip);
    for y in 310..345 {
        for x in 325..345 {
            im.put_pixel(x, y, image::Rgb([233, 195, 170]));
        }
    }
    assert!(lowered(&im, 50, 500).unwrap().grip);
    let a = lowered(&im, 50, 500).unwrap().patch;
    assert!(!metallic_head(&im, a));
    for y in 480..547 {
        for x in 305..376 {
            im.put_pixel(x, y, image::Rgb([128, 133, 143]));
        }
    }
    assert!(metallic_head(&im, a));
    assert!(a.x > 500 && a.x + a.w >= 940 && a.y + a.h >= 911);
    let mirror = image::imageops::flip_horizontal(&im);
    let b = lowered(&mirror, 50, 500).unwrap().patch;
    assert!(b.x < 500 && b.w == a.w);
    for (x, y, p) in mirror.enumerate_pixels() {
        if *p != image::Rgb([250; 3]) {
            im.put_pixel(x, y, *p);
        }
    }
    assert!(lowered(&im, 50, 500).is_none());
}
