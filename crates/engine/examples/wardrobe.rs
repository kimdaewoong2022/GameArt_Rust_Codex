//! Opt-in multiple-character comparison. Only generates in an isolated QA project.
#[path = "support/server_args.rs"]
mod server_args;
mod support;
use anyhow::{Context, Result, ensure};
use gameart_engine::Engine;
use gameart_studio::ReviewInput;
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::generate;
const BASE: &str = "A single original adult fantasy adventurer in a neutral standing pose facing straight towards the viewer. Show the entire body centered on a plain ivory paper background, from the top of the head to both boots, including all equipment with generous empty margins on every side. Detailed stylized painted game character art, fine dark ink outlines, clean flat colors with soft shading.";
const CASES: [(&str, &str, &str); 4] = [
    (
        "mage",
        "9330",
        "A lean woman astronomer mage with a dark bob cut, brown skin and blue eyes, wearing a long indigo blue robe with a gold crescent moon clasp at her neck, two gold border stripes, cream sash, black boots. She holds one tall straight wooden magic staff with a large gold crescent and a cyan orb inside the crescent in her right hand, at the LEFT of the picture, standing upright beside her. Her other hand is empty.",
    ),
    (
        "guard",
        "9139",
        "A broad stocky adult warrior with red hair, square red beard, a bare head and a stern face. He wears a crimson short tunic, round silver shoulder armor with brass rivets, a wide brown leather belt with a square gold buckle and dark boots. He clearly grips a large single-blade steel battle axe with one hand. A long upright wooden handle reaches down to the ground beside his body at the far right of the image and the axe blade is level with his shoulders. Other hand empty.",
    ),
    (
        "duelist",
        "9752",
        "A tall elegant adult woman swordsman with a long black high ponytail tied with a vermilion ribbon. She wears a short ivory wrap jacket with red edge piping and a red diamond brooch, wide navy hakama trousers, black sandals. A single red scabbard with a sheathed sword, gold guard and black hilt tucked into her sash at one hip. Both hands empty and lowered.",
    ),
    (
        "scout",
        "9216",
        "A cheerful adult desert scout with curly brown hair, round goggles pushed up above his forehead, freckles and green eyes. He wears a mustard short jacket with two black bands around each sleeve, a turquoise neck scarf with a round gold pin, olive pants and brown boots. One boxy red leather satchel with a rectangular gold clasp hanging from his belt on his right hip at the LEFT of the picture. Both arms relaxed with empty hands.",
    ),
];

fn create(engine: &Engine) -> Result<()> {
    let db = &engine.studio;
    for (name, seed, description) in CASES {
        let pid = db.create_project(serde_json::from_value(json!({
            "name":name,"genre":"adventure","aspect":"16:9",
            "style":{"palette":"ochre","line":"ink","detail":"paper","lighting":"soft","exclusions":"logos"}
        }))?)?.id;
        println!("CASE {name} {pid}");
        let parent = generate(
            engine,
            &pid,
            json!({"width":832,"height":1216,"views":[""],"seeds":[seed],
            "prompt":format!("{BASE} {description}")}),
        )?
        .remove(0);
        db.review_asset(
            &pid,
            &parent.id,
            ReviewInput {
                status: "approved".into(),
                checklist: vec!["기준본".into()],
                actor: "QA fixture".into(),
                notes: "Local test only".into(),
            },
        )?;
        let source = db.derive_reference(&pid, &parent.id)?;
        ensure!(source.sha256 == parent.output.unwrap().sha256);
    }
    Ok(())
}
fn settings(name: &str) -> (Value, [u32; 3], [u32; 4]) {
    match name {
        "mage" => (
            json!({"hair":"short straight black bob","outfit":"indigo robe, ivory sash and front panel","ornaments":"one gold ring pendant centered on the front neckline, paired gold trim lines on cuffs and hem","weapon":"one upright brown staff topped by a gold crescent cradling a bright cyan orb","weaponSide":"right hand"}),
            [238, 62, 384],
            [500, 414, 155, 156],
        ),
        "scout" => (
            json!({"hair":"curly brown hair","headwear":"round brown goggles on the forehead","outfit":"mustard jacket and turquoise scarf, olive trousers","ornaments":"one black band around each sleeve, round gold pin on the front of the scarf","equipment":"two red rectangular leather pouches with square brass clasps, the larger on the right hip and smaller on the left hip"}),
            [208, 24, 416],
            [500, 377, 156, 156],
        ),
        "guard" => (
            json!({"hair":"short red hair and full red beard","outfit":"short crimson tunic, brown leather bracers and boots","ornaments":"two silver shoulder plates with small brass studs, square gold front belt buckle","weapon":"one long brown wooden battle axe with a single broad notched silver blade pointing DOWN next to the boot, handle held at thigh level","weaponSide":"left hand","equipment":"small brown leather belt pouch at right hip"}),
            [220, 16, 376],
            [500, 368, 175, 203],
        ),
        "duelist" => (
            json!({"hair":"long high black ponytail with a thin red tie","outfit":"ivory short sleeve wrap jacket, wide navy hakama trousers, sandals","ornaments":"slim red border on sleeves and crossed lapels, small red diamond clasp on front","weapon":"one sheathed short sword in a lacquer red scabbard with a black grip and thin gold crossguard, tucked diagonally into the waist sash","weaponSide":"left hip"}),
            [232, 12, 384],
            [500, 426, 143, 142],
        ),
        _ => unreachable!(),
    }
}
// Regions in the front reference, away from the hand and turning torso.
fn rear_patch(name: &str) -> Option<[u32; 4]> {
    match name {
        "mage" => Some([120, 48, 240, 270]),
        "guard" => Some([742, 745, 239, 216]),
        _ => None,
    }
}

fn check_patch(reference: &Path, result: &Path, [x, y, w, h]: [u32; 4]) -> Result<()> {
    let front = image::open(reference)?.into_rgb8();
    let back = image::open(result)?.into_rgb8();
    let (width, height) = front.dimensions();
    ensure!(front.dimensions() == back.dimensions());
    let mut checked = 0;
    for j in y * height / 1000 + 4..((y + h) * height).div_ceil(1000) - 4 {
        for i in x * width / 1000 + 4..((x + w) * width).div_ceil(1000) - 4 {
            ensure!(
                front.get_pixel(i, j) == back.get_pixel(width - 1 - i, j),
                "changed rear patch at {i}, {j}"
            );
            checked += 1;
        }
    }
    ensure!(checked > 0);
    println!("PATCH matched={checked}");
    Ok(())
}

const FRONT: &str = "Full-body front view, facing the viewer.";
const SIDE: &str = "Full-body profile showing the character's own left side.";
const BACK: &str = "Full-body rear view, facing away from the viewer.";
const FACES: [&str; 3] = [
    "Head and shoulders portrait with a gentle smile.",
    "Head and shoulders portrait with a surprised expression.",
    "Head and shoulders portrait with a serious frown.",
];

fn assess(
    path: &Path,
    pid: &str,
    id: &str,
    parent: &image::RgbImage,
    face: [u32; 4],
) -> Result<u64> {
    let portrait = image::open(
        path.join("projects")
            .join(pid)
            .join("originals")
            .join(format!("{id}.png")),
    )?
    .into_rgb8();
    let [cx, cy, rx, ry] = face.map(f64::from);
    let mut changed = 0;
    let mut total = 0;
    let mut inner = 0;
    for (x, y, p) in portrait.enumerate_pixels() {
        let dx = ((x as f64 + 0.5) * 1000. / 1024. - cx) / rx;
        let dy = ((y as f64 + 0.5) * 1000. / 1024. - cy) / ry;
        let differs = p != parent.get_pixel(x, y);
        if dx * dx + dy * dy >= 1.0 {
            total += 1;
            if differs {
                changed += 1;
            }
        } else if differs {
            inner += 1;
        }
    }
    ensure!(inner > 0);
    println!("MASK {id} outside={changed}/{total} changed_inside={inner}");
    Ok(changed)
}

fn compare(
    engine: &Engine,
    path: &Path,
    mode: &str,
    filter: Option<&str>,
    subset: Option<&str>,
) -> Result<()> {
    let db = &engine.studio;
    let old = mode == "--legacy";
    ensure!(old || mode == "--verify");
    let projects = db.projects()?;
    let mut completed = 0;
    for (name, _, _) in CASES {
        if filter.is_some_and(|f| f != "all" && f != name) {
            continue;
        }
        let pid = &projects
            .iter()
            .find(|p| p.name == name)
            .context("missing fixture")?
            .id;
        let source = db
            .references(pid)?
            .into_iter()
            .next()
            .context("use --create first")?;
        let parent = source.parent_job_id.as_deref().context("missing parent")?;
        let root = db.job(pid, parent)?;
        ensure!(root.output.context("missing original")?.sha256 == source.sha256);
        let (mut locks, [x, y, size], face) = settings(name);
        println!("CASE {name} {pid} {parent} {}", source.sha256);
        if old {
            let fields = locks.as_object_mut().unwrap();
            for (key, target) in [
                ("ornaments", "outfit"),
                ("weapon", "equipment"),
                ("weaponSide", "orientation"),
            ] {
                if let Some(s) = fields.remove(key) {
                    let start = fields.get(target).and_then(Value::as_str).unwrap_or("");
                    let value = format!("{start} {}", s.as_str().unwrap());
                    fields.insert(target.into(), json!(value.trim()));
                }
            }
        }
        let mut results = vec![];
        let prompt = "Keep the exact same character, face, hairstyle, outfit, colors and equipment attachment points. Preserve the original illustration style.";
        if subset != Some("faces") {
            let views = match subset {
                Some("side") => vec![SIDE],
                Some("back") => vec![BACK],
                Some("front") => vec![FRONT],
                Some("angles") => vec![SIDE, BACK],
                _ => vec![FRONT, SIDE, BACK],
            };
            let mut b = json!({"width":832,"height":1216,"seeds":["8302"],"referenceId":source.id,
            "prompt":prompt,"views":views,"mirrorRear":views.contains(&BACK),"locks":locks});
            let patch = rear_patch(name).filter(|_| !old && views.contains(&BACK));
            if let Some([x, y, w, h]) = patch {
                b["rearPatches"] = json!([{"x":x,"y":y,"w":w,"h":h}]);
            }
            results = generate(engine, pid, b)?;
            if let Some(patch) = patch {
                let rear = results
                    .iter()
                    .find(|j| j.view == BACK)
                    .context("missing rear")?;
                check_patch(
                    &db.reference_path(pid, &source.id)?,
                    &db.image_path(pid, &rear.id)?,
                    patch,
                )?;
            }
        }
        if subset.is_none() || subset == Some("faces") {
            let mut b = json!({"width":1024,"height":1024,"seeds":["8401"],"referenceId":source.id,
            "prompt":prompt,"views":FACES,"portraitCrop":{"x":x,"y":y,"size":size},"locks":locks});
            if !old {
                let [cx, cy, rx, ry] = face;
                b["faceMask"] = json!({"cx":cx,"cy":cy,"rx":rx,"ry":ry});
            }
            let portraits = generate(engine, pid, b)?;
            let image = image::open(db.reference_path(pid, &source.id)?)?.into_rgb8();
            let frame = image::imageops::crop_imm(&image, x, y, size, size).to_image();
            let base =
                image::imageops::resize(&frame, 1024, 1024, image::imageops::FilterType::Lanczos3);
            let mut hashes = std::collections::HashSet::new();
            for job in &portraits {
                let changed = assess(path, pid, &job.id, &base, face)?;
                ensure!(old || changed == 0, "pixels outside mask changed");
                ensure!(
                    hashes.insert(&job.output.as_ref().unwrap().sha256),
                    "identical expressions"
                );
            }
            results.extend(portraits);
        }
        ensure!(
            results
                .iter()
                .all(|j| j.parent_job_id.as_deref() == Some(parent)
                    && j.reference_id.as_ref() == Some(&source.id)
                    && serde_json::to_value(&j.locks).unwrap() == locks)
        );
        completed += results.len();
    }
    ensure!(completed > 0);
    println!("Verified {completed} derived images");
    Ok(())
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().context("mode required")?;
    ensure!(matches!(
        mode.as_str(),
        "--create" | "--verify" | "--legacy"
    ));
    let target = server_args::parse(&mut args)?;
    let key = args.next().context("QA run name required")?;
    ensure!(!key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let select = args.next();
    let subset = args.next();
    ensure!(
        args.next().is_none()
            && (mode != "--create" || select.is_none())
            && select
                .as_deref()
                .is_none_or(|name| name == "all" || CASES.iter().any(|case| case.0 == name))
            && matches!(
                subset.as_deref(),
                None | Some("front" | "side" | "back" | "angles" | "faces")
            ),
        "시험 이름 뒤의 캐릭터와 시점을 확인하세요."
    );
    let path = std::env::current_dir()?.join(".local/wardrobe").join(key);
    if mode == "--create" {
        fs::create_dir_all(".local/wardrobe")?;
        fs::create_dir(&path)?;
    }
    ensure!(path.is_dir());
    let engine = Engine::open(&path)?;
    let report = engine.diagnose(target)?;
    ensure!(
        report.ready && report.edit_ready,
        "generation and edit server required"
    );
    if mode == "--create" {
        return create(&engine);
    }
    compare(&engine, &path, &mode, select.as_deref(), subset.as_deref())
}
