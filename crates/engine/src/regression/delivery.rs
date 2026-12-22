use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_studio::RightsInput;
use image::{
    GrayImage, ImageEncoder, Luma, Rgb, RgbImage, Rgba, RgbaImage, codecs::png::PngEncoder,
};
use std::collections::BTreeSet;

// Synthetic input with identifiable borders and a private metadata field. No GPU is used.
pub(super) fn complete(db: &Studio, pid: &str, job: &Job, model_hash: &str) {
    let pixels = RgbImage::from_fn(512, 512, |x, y| {
        if !(128..384).contains(&x) {
            Rgb([20, 140, 80])
        } else if y < 128 {
            Rgb([0, 100, 240])
        } else {
            Rgb([240, 160, 40])
        }
    });
    let mut bytes = Vec::new();
    let mut encoder = PngEncoder::new(&mut bytes);
    encoder
        .set_exif_metadata(b"II*\0\x08\0\0\0\0\0\0\0\0\0private-workflow-marker".to_vec())
        .unwrap();
    encoder
        .write_image(pixels.as_raw(), 512, 512, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("private-workflow-marker"));
    db.submitted(pid, &job.id, &Uuid::new_v4().to_string(), 8188)
        .unwrap();
    db.saving(pid, &job.id).unwrap();
    let sha256 = media::save(db, pid, job, &bytes).unwrap();
    db.succeed(
        pid,
        &job.id,
        Output {
            width: 512,
            height: 512,
            sha256,
            model_hash: model_hash.into(),
            graph_hash: graph_hash_for_job(job),
            server_version: "0.49.0".into(),
            elapsed_ms: 7,
        },
    )
    .unwrap();
}

fn review(db: &Studio, pid: &str, jid: &str, status: &str) {
    db.review_asset(
        pid,
        jid,
        ReviewInput {
            status: status.into(),
            actor: "private-reviewer".into(),
            notes: "private-review-comment".into(),
            checklist: vec!["구도".into()],
        },
    )
    .unwrap();
}

fn permit(key: String) -> RightsInput {
    RightsInput {
        key,
        status: "approved".into(),
        scope: "delivery".into(),
        actor: "private-actor".into(),
        evidence: "private-contract".into(),
        origin: "private-origin".into(),
        expires_at: None,
        attribution: "Studio Attribution".into(),
    }
}

fn grant_all(db: &Studio, pid: &str, jid: &str) {
    for source in db.rights(pid, jid).unwrap().sources {
        if source.history.is_empty() {
            db.record_rights(pid, jid, permit(source.key)).unwrap();
        }
    }
    assert!(db.rights(pid, jid).unwrap().blockers.is_empty());
}

fn setup(root: &Path, approved: bool) -> (Engine, String, Job) {
    let (engine, pid, job) = attempt(root);
    complete(&engine.studio, &pid, &job, WEIGHTS[0].sha);
    if approved {
        review(&engine.studio, &pid, &job.id, "approved");
        grant_all(&engine.studio, &pid, &job.id);
    }
    (engine, pid, job)
}

fn item(job: &Job, name: &str) -> Value {
    json!({"jobId":job.id,"name":name,"format":"png","width":512,"height":512,
        "fit":"original","cropConfirmed":false,"pivot":[0.5,0.75],"mask":null,
        "edgeConfirmed":false,"framingConfirmed":true})
}

fn request_for(name: &str, items: Vec<Value>) -> Delivery {
    serde_json::from_value(json!({"name":name,"actor":"private-publisher","items":items})).unwrap()
}

fn encoded(image: DynamicImage) -> String {
    let mut bytes = Cursor::new(vec![]);
    image.write_to(&mut bytes, ImageFormat::Png).unwrap();
    STANDARD.encode(bytes.into_inner())
}

fn masked(job: &Job) -> Value {
    let mut data = item(job, "keeper");
    data["mask"] = json!(encoded(
        GrayImage::from_fn(512, 512, |x, _| Luma([match x {
            0..128 => 0,
            128..160 => 128,
            _ => 255,
        }]))
        .into()
    ));
    data["maskRights"] = json!({"origin":"private-mask-origin","evidence":"private-mask-proof","attribution":"Mask Artist"});
    data["edgeConfirmed"] = json!(true);
    data
}

fn mask_permit(data: &Value) -> RightsInput {
    let mask = STANDARD.decode(data["mask"].as_str().unwrap()).unwrap();
    let rights = &data["maskRights"];
    RightsInput {
        origin: rights["origin"].as_str().unwrap().into(),
        evidence: rights["evidence"].as_str().unwrap().into(),
        attribution: rights["attribution"].as_str().unwrap().into(),
        ..permit(format!("mask:{}", weights::hash(&mask)))
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn grayscale_alpha_zip_credits_and_private_record_are_separated() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = setup(folder.path(), true);
    let db = &engine.studio;
    let input = masked(&job);
    db.record_mask_rights(&pid, mask_permit(&input)).unwrap();
    let mask = STANDARD.decode(input["mask"].as_str().unwrap()).unwrap();
    let mut padded = input.clone();
    padded["name"] = json!("portrait");
    padded["format"] = json!("webp");
    padded["fit"] = json!("pad");
    padded["height"] = json!(256);
    let path = deliver(db, &pid, request_for("release", vec![input, padded])).unwrap();
    let public = path.join("delivery");
    let original = fs::read(db.image_path(&pid, &job.id).unwrap()).unwrap();
    assert!(String::from_utf8_lossy(&original).contains("private-workflow-marker"));
    let png = fs::read(public.join("keeper.png")).unwrap();
    let alpha = image::load_from_memory_with_format(&png, ImageFormat::Png)
        .unwrap()
        .into_rgba8();
    assert_eq!(alpha.dimensions(), (512, 512));
    assert_eq!(alpha.get_pixel(20, 200).0, [0, 0, 0, 0]);
    assert_eq!(alpha.get_pixel(140, 200).0, [240, 160, 40, 128]);
    assert_eq!(alpha.get_pixel(220, 200).0, [240, 160, 40, 255]);
    let webp = fs::read(public.join("portrait.webp")).unwrap();
    assert_eq!(&webp[12..16], b"VP8L");
    let scaled = image::load_from_memory_with_format(&webp, ImageFormat::WebP)
        .unwrap()
        .into_rgba8();
    assert_eq!(scaled.dimensions(), (512, 256));
    assert_eq!(scaled.get_pixel(460, 128).0, [0, 0, 0, 0]);
    assert_eq!(scaled.get_pixel(256, 128).0, [240, 160, 40, 255]);
    let edge = scaled.get_pixel(198, 128).0;
    assert_eq!(edge[3], 128);
    assert!(edge[0].abs_diff(240) <= 1 && edge[1].abs_diff(160) <= 1 && edge[2].abs_diff(40) <= 1);

    let manifest = read_json(&public.join("manifest.json"));
    assert_eq!(manifest["schema_version"], 1);
    assert_eq!(
        manifest["assets"][0],
        json!({"key":"keeper","file":"keeper.png",
        "width":512,"height":512,"pivot":[0.5,0.75],"origin":"top_left","alpha":true})
    );
    assert_eq!(manifest["assets"][1]["height"], 256);
    assert_eq!(
        fs::read_to_string(public.join("credits.txt")).unwrap(),
        "Mask Artist\nStudio Attribution"
    );
    let log = read_json(&path.join("private/record.json"));
    assert_eq!(
        log["manifestSha256"],
        weights::hash(&fs::read(public.join("manifest.json")).unwrap())
    );
    assert_eq!(log["assets"][0]["job"]["prompt"], job.prompt);
    assert_eq!(log["assets"][0]["outputSha256"], weights::hash(&png));
    assert_eq!(log["assets"][1]["outputSha256"], weights::hash(&webp));
    assert_eq!(log["assets"][0]["maskSha256"], weights::hash(&mask));
    let audit = &log["assets"][0]["maskAudit"]["sources"][0];
    assert_eq!(audit["key"], format!("mask:{}", weights::hash(&mask)));
    assert_eq!(audit["history"][0]["status"], "approved");
    assert_eq!(audit["history"][0]["evidence"], "private-mask-proof");
    assert!(log["assets"][0]["item"].get("mask").is_none());
    assert_eq!(
        fs::read(path.join("private/keeper.mask.png")).unwrap(),
        mask
    );
    assert_eq!(log["weights"].as_array().unwrap().len(), 3);

    let mut zip = zip::ZipArchive::new(File::open(path.join("delivery.zip")).unwrap()).unwrap();
    let permitted = BTreeSet::from([
        "credits.txt",
        "manifest.json",
        "keeper.png",
        "portrait.webp",
    ]);
    assert_eq!(zip.len(), permitted.len());
    assert_eq!(zip.file_names().collect::<BTreeSet<_>>(), permitted);
    for name in permitted {
        let mut bytes = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, fs::read(public.join(name)).unwrap());
        let text = String::from_utf8_lossy(&bytes);
        for secret in [
            "private-",
            &job.prompt,
            &job.id,
            &pid,
            &job.seed,
            WEIGHTS[0].sha,
            "eXIf",
            "tEXt",
            "iTXt",
            "zTXt",
            "EXIF",
            "XMP ",
        ] {
            assert!(!text.contains(secret), "{name} exposed {secret}");
        }
    }
}

#[test]
fn center_crop_and_opaque_padding_are_exact_and_cannot_overwrite() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = setup(folder.path(), true);
    let db = &engine.studio;
    let mut crop = item(&job, "crop");
    crop["format"] = json!("webp");
    crop["fit"] = json!("crop");
    crop["width"] = json!(256);
    crop["cropConfirmed"] = json!(true);
    let mut pad = item(&job, "pad");
    pad["fit"] = json!("pad");
    pad["width"] = json!(768);
    let path = deliver(db, &pid, request_for("publish", vec![crop, pad])).unwrap();
    let crop = fs::read(path.join("delivery/crop.webp")).unwrap();
    assert_eq!(&crop[12..16], b"VP8L");
    let decoded = image::load_from_memory_with_format(&crop, ImageFormat::WebP).unwrap();
    assert!(!decoded.color().has_alpha());
    let expected = image::open(db.image_path(&pid, &job.id).unwrap())
        .unwrap()
        .crop_imm(128, 0, 256, 512);
    assert_eq!(decoded.to_rgb8(), expected.to_rgb8());
    let padded = image::open(path.join("delivery/pad.png")).unwrap();
    assert!(!padded.color().has_alpha());
    let rgb = padded.to_rgb8();
    assert_eq!(rgb.dimensions(), (768, 512));
    assert_eq!(rgb.get_pixel(127, 10).0, [0, 0, 0]);
    assert_eq!(rgb.get_pixel(128, 10).0, [20, 140, 80]);
    assert_eq!(rgb.get_pixel(639, 10).0, [20, 140, 80]);
    assert_eq!(rgb.get_pixel(640, 10).0, [0, 0, 0]);
    assert!(deliver(db, &pid, request_for("PUBLISH", vec![item(&job, "crop")])).is_err());
    assert_eq!(fs::read(path.join("delivery/crop.webp")).unwrap(), crop);
}

#[test]
fn invalid_settings_duplicate_keys_or_masks_never_publish_partial_output() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = setup(folder.path(), true);
    let db = &engine.studio;
    let root = db.project_dir(&pid).unwrap();
    let reject = |items: Vec<Value>, reason: &str| {
        let error = deliver(db, &pid, request_for("blocked", items))
            .unwrap_err()
            .to_string();
        assert!(error.contains(reason), "{error}");
        assert!(!root.join("exports/blocked").exists());
        assert_eq!(fs::read_dir(root.join("staging")).unwrap().count(), 0);
    };
    reject(vec![], "1~100");
    reject(vec![item(&job, "hero"), item(&job, "Hero")], "중복");
    for (field, value, reason) in [
        ("name", json!("../safe"), "예약어"),
        ("name", json!("CON"), "예약어"),
        ("format", json!("jpg"), "무손실"),
        ("width", json!(9000), "8192"),
        ("pivot", json!([1.01, 0.5]), "피벗"),
        ("framingConfirmed", json!(false), "구도"),
        ("fit", json!("crop"), "승인"),
        ("height", json!(256), "원본 유지"),
        ("fit", json!("stretch"), "잘못된"),
    ] {
        let mut data = item(&job, "hero");
        data[field] = value;
        reject(vec![data], reason);
    }
    let template = masked(&job);
    db.record_mask_rights(&pid, mask_permit(&template)).unwrap();
    for (field, value, reason) in [
        ("edgeConfirmed", json!(false), "가장자리"),
        ("maskRights", Value::Null, "RIGHTS_BLOCKED"),
        ("mask", json!("!"), "전송"),
        (
            "mask",
            json!(encoded(DynamicImage::new_luma8(32, 32))),
            "해상도",
        ),
        (
            "mask",
            json!(encoded(DynamicImage::new_luma8(512, 512))),
            "투명·불투명",
        ),
        (
            "mask",
            json!(encoded(GrayImage::from_pixel(512, 512, Luma([255])).into())),
            "투명·불투명",
        ),
        (
            "mask",
            json!(encoded(
                RgbImage::from_pixel(512, 512, Rgb([20, 80, 40])).into()
            )),
            "회색조",
        ),
        (
            "mask",
            json!(encoded(
                RgbaImage::from_pixel(512, 512, Rgba([20, 20, 20, 96])).into()
            )),
            "회색조",
        ),
    ] {
        let mut data = template.clone();
        data[field] = value;
        if field == "mask" && data["mask"] != "!" {
            db.record_mask_rights(&pid, mask_permit(&data)).unwrap();
        }
        reject(vec![data], reason);
    }
    // Mask passes at source, but the approved crop would lose all transparent pixels.
    let mut cropped = template;
    cropped["fit"] = json!("crop");
    cropped["cropConfirmed"] = json!(true);
    cropped["width"] = json!(256);
    reject(vec![cropped], "투명·불투명");
}

#[test]
fn latest_review_missing_expired_restricted_revoked_or_corrupt_source_blocks_delivery() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = setup(folder.path(), false);
    let db = &engine.studio;
    let export = || deliver(db, &pid, request_for("check", vec![item(&job, "keeper")]));
    assert!(export().unwrap_err().to_string().contains("미채택"));
    review(db, &pid, &job.id, "approved");
    assert!(export().unwrap_err().to_string().contains("누락"));
    grant_all(db, &pid, &job.id);
    let key = format!("asset:{}", job.id);
    for (status, scope, expiry, reason) in [
        ("approved", "delivery", Some("2000-01-01"), "기간 만료"),
        ("approved", "internal", None, "내부 사용"),
        ("restricted", "delivery", None, "이용 제한"),
        ("revoked", "delivery", None, "권리 철회"),
    ] {
        db.record_rights(
            &pid,
            &job.id,
            RightsInput {
                status: status.into(),
                scope: scope.into(),
                expires_at: expiry.map(str::to_owned),
                ..permit(key.clone())
            },
        )
        .unwrap();
        assert!(export().unwrap_err().to_string().contains(reason));
    }
    db.record_rights(&pid, &job.id, permit(key)).unwrap();
    review(db, &pid, &job.id, "rejected");
    assert!(export().unwrap_err().to_string().contains("미채택"));
    review(db, &pid, &job.id, "approved");
    fs::write(db.image_path(&pid, &job.id).unwrap(), b"changed").unwrap();
    assert!(export().unwrap_err().to_string().contains("HASH_MISMATCH"));
    assert!(!db.project_dir(&pid).unwrap().join("exports/check").exists());
}

#[test]
fn approved_style_source_is_verified_across_asset_kinds_before_delivery() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, root) = setup(folder.path(), true);
    let db = &engine.studio;
    let source = db.derive_reference(&pid, &root.id).unwrap();
    let background = import_reference(
        db,
        &pid,
        "style-scene.png",
        &encoded(RgbImage::from_pixel(128, 72, Rgb([60, 104, 111])).into()),
        true,
    )
    .unwrap();
    let project = db
        .save_project(
            &pid,
            gameart_studio::ProjectInput {
                name: "항구".into(),
                genre: "어드벤처".into(),
                aspect: "1:1".into(),
                style: gameart_studio::Style {
                    style_reference_id: Some(source.id.clone()),
                    secondary_style_reference_id: Some(background.id.clone()),
                    palette_strength: 67,
                    ..db.style_at(&pid, 1).unwrap()
                },
            },
        )
        .unwrap();
    let batch = serde_json::from_value(json!({
        "batchId":Uuid::new_v4().to_string(),"version":project.version,"kind":"background",
        "mode":"real","views":[""],"seeds":["12"],"excluded":[],
        "prompt":"a new harbor","width":512,"height":512,"projectStyle":true
    }))
    .unwrap();
    db.enqueue_batch(&pid, batch).unwrap();
    let child = db.claim_next(&pid, true).unwrap().unwrap();
    assert!(child.parent_job_id.is_none());
    complete(db, &pid, &child, WEIGHTS[0].sha);
    review(db, &pid, &child.id, "approved");
    grant_all(db, &pid, &child.id);
    let publish = |name| deliver(db, &pid, request_for(name, vec![item(&child, "harbor")]));
    let path = publish("first").unwrap();
    let log = read_json(&path.join("private/record.json"));
    assert_eq!(log["assets"][0]["referenceChain"][0]["id"], source.id);
    assert_eq!(log["assets"][0]["referenceChain"][1]["id"], background.id);
    let preview = |name| {
        export_png(
            db,
            &pid,
            &child.id,
            name,
            Proof {
                actor: "내부 담당자",
                evidence: "테스트",
                rights_confirmed: true,
            },
        )
    };
    let output = preview("pair").unwrap();
    let record = read_json(&output.parent().unwrap().join("private/record.json"));
    assert_eq!(record["job"]["paletteStrength"], 67);
    assert_eq!(record["styleReference"]["sha256"], source.sha256);
    assert_eq!(
        record["secondaryStyleReference"]["sha256"],
        background.sha256
    );
    let secondary = db.reference_path(&pid, &background.id).unwrap();
    let saved = fs::read(&secondary).unwrap();
    fs::write(&secondary, b"changed").unwrap();
    assert!(
        publish("tampered")
            .unwrap_err()
            .to_string()
            .contains("HASH_MISMATCH")
    );
    assert!(
        preview("tampered")
            .unwrap_err()
            .to_string()
            .contains("HASH_MISMATCH")
    );
    fs::write(secondary, saved).unwrap();
    fs::write(db.image_path(&pid, &root.id).unwrap(), b"changed").unwrap();
    assert!(
        publish("second")
            .unwrap_err()
            .to_string()
            .contains("HASH_MISMATCH")
    );
}

#[test]
fn revoking_a_grandparent_blocks_future_exports_without_changing_published_files() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, root) = setup(folder.path(), true);
    let db = &engine.studio;
    let derive = |parent: &Job| {
        let reference = db.derive_reference(&pid, &parent.id).unwrap();
        let batch = serde_json::from_value(json!({
            "batchId":Uuid::new_v4().to_string(),"version":1,"kind":"character",
            "mode":"real","views":[""],"seeds":["42"],"excluded":[],
            "prompt":"keep the same face","width":512,"height":512,
            "parentJobId":parent.id,"referenceId":reference.id
        }))
        .unwrap();
        db.enqueue_batch(&pid, batch).unwrap();
        let child = db.claim_next(&pid, true).unwrap().unwrap();
        complete(db, &pid, &child, WEIGHTS[0].sha);
        review(db, &pid, &child.id, "approved");
        grant_all(db, &pid, &child.id);
        child
    };
    let child = derive(&root);
    let grandchild = derive(&child);
    let publish = |name| {
        deliver(
            db,
            &pid,
            request_for(name, vec![item(&grandchild, "keeper")]),
        )
    };
    let first = publish("first").unwrap();
    let log = read_json(&first.join("private/record.json"));
    assert_eq!(
        log["assets"][0]["referenceChain"].as_array().unwrap().len(),
        2
    );
    let archive = fs::read(first.join("delivery.zip")).unwrap();
    db.record_rights(
        &pid,
        &root.id,
        RightsInput {
            status: "revoked".into(),
            ..permit(format!("asset:{}", root.id))
        },
    )
    .unwrap();
    assert!(
        publish("second")
            .unwrap_err()
            .to_string()
            .contains("권리 철회")
    );
    assert!(!first.with_file_name("second").exists());
    assert_eq!(fs::read(first.join("delivery.zip")).unwrap(), archive);
}

#[test]
fn mask_decision_must_be_current_for_the_exact_bytes_and_proof() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = setup(folder.path(), true);
    let db = &engine.studio;
    let input = masked(&job);
    let reject = |data: Value| {
        let error = deliver(db, &pid, request_for("mask_test", vec![data]))
            .unwrap_err()
            .to_string();
        assert!(error.contains("RIGHTS_BLOCKED"), "{error}");
        assert!(
            !db.project_dir(&pid)
                .unwrap()
                .join("exports/mask_test")
                .exists()
        );
    };
    // An inline declaration alone must not grant permission.
    reject(input.clone());
    db.record_mask_rights(&pid, mask_permit(&input)).unwrap();
    let mut different = input.clone();
    different["mask"] = json!(encoded(
        GrayImage::from_fn(512, 512, |x, _| Luma([if x < 129 { 0 } else { 255 }])).into()
    ));
    reject(different);
    for field in ["origin", "evidence", "attribution"] {
        let mut mismatched = input.clone();
        mismatched["maskRights"][field] = json!("changed");
        reject(mismatched);
    }
    for (status, expiry, scope) in [
        ("approved", Some("2000-01-01"), "delivery"),
        ("approved", None, "internal"),
        ("restricted", None, "delivery"),
        ("revoked", None, "delivery"),
    ] {
        db.record_mask_rights(
            &pid,
            RightsInput {
                status: status.into(),
                expires_at: expiry.map(str::to_owned),
                scope: scope.into(),
                ..mask_permit(&input)
            },
        )
        .unwrap();
        reject(input.clone());
    }
    // A fresh decision is required even after a previous approval.
    db.record_mask_rights(&pid, mask_permit(&input)).unwrap();
    let path = deliver(db, &pid, request_for("mask_test", vec![input])).unwrap();
    assert!(path.join("delivery/keeper.png").is_file());
}

#[test]
fn approval_for_current_weights_cannot_authorize_a_different_backbone_digest() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = attempt(folder.path());
    let db = &engine.studio;
    complete(db, &pid, &job, WEIGHTS[1].sha);
    review(db, &pid, &job.id, "approved");
    grant_all(db, &pid, &job.id);
    let result = deliver(
        db,
        &pid,
        request_for("wrong_model", vec![item(&job, "keeper")]),
    );
    assert!(result.unwrap_err().to_string().contains("VERSION_MISMATCH"));
    assert!(
        !db.project_dir(&pid)
            .unwrap()
            .join("exports/wrong_model")
            .exists()
    );
}

#[test]
fn delivery_pins_each_reference_transform_and_requires_restore_after_trash() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, root) = setup(folder.path(), true);
    let db = &engine.studio;
    let source = db.derive_reference(&pid, &root.id).unwrap();
    let crop = json!({"x":111,"y":32,"size":288});
    let mask = json!({"cx":500,"cy":400,"rx":220,"ry":200});
    let patches = json!([{"x":110,"y":150,"w":90,"h":760}]);
    let batch = serde_json::from_value(json!({
        "batchId":Uuid::new_v4().to_string(),"version":1,"kind":"character",
        "mode":"real","seeds":["42"],"excluded":[],
        "views":["Full body.", "Head and shoulders portrait with a gentle smile.",
                 "Head and shoulders portrait with a serious frown.",
                 "Full-body rear view, facing away from the viewer."],
        "prompt":"keep the same face","width":512,"height":512,
        "referenceId":source.id,"portraitCrop":crop,"faceMask":mask,
        "mirrorRear":true,"rearPatches":patches
    }))
    .unwrap();
    db.enqueue_batch(&pid, batch).unwrap();
    let claim = || db.claim_next(&pid, true).unwrap().unwrap();
    let full = claim();
    assert!(full.portrait_crop.is_none() && !full.mirror_rear);
    assert_eq!(graph_hash_for_job(&full), edit_graph_hash());
    complete(db, &pid, &full, WEIGHTS[0].sha);

    let finish = |job: &Job| {
        complete(db, &pid, job, WEIGHTS[0].sha);
        review(db, &pid, &job.id, "approved");
        grant_all(db, &pid, &job.id);
    };
    let publish = |job| deliver(db, &pid, request_for("face", vec![item(job, "portrait")]));
    let mut wrong = claim();
    wrong.portrait_crop.as_mut().unwrap().x += 1;
    finish(&wrong);
    assert!(
        publish(&wrong)
            .unwrap_err()
            .to_string()
            .contains("VERSION_MISMATCH")
    );
    let portrait = claim();
    assert!(!portrait.mirror_rear);
    finish(&portrait);
    db.trash_asset(&pid, &portrait.id).unwrap();
    assert!(
        publish(&portrait)
            .unwrap_err()
            .to_string()
            .contains("휴지통")
    );
    db.restore_asset(&pid, &portrait.id).unwrap();
    let path = publish(&portrait).unwrap();
    let record = read_json(&path.join("private/record.json"));
    assert_eq!(record["assets"][0]["job"]["portraitCrop"], crop);
    assert_eq!(record["assets"][0]["job"]["faceMask"], mask);
    assert_eq!(
        record["assets"][0]["job"]["output"]["graphHash"],
        graph_hash_for_job(&portrait)
    );
    let public = read_json(&path.join("delivery/manifest.json")).to_string();
    assert!(!public.contains("portraitCrop") && !public.contains("graphHash"));
    assert!(!public.contains("faceMask"));
    let rear = claim();
    assert!(rear.mirror_rear && rear.portrait_crop.is_none());
    finish(&rear);
    let path = deliver(db, &pid, request_for("back", vec![item(&rear, "rear")])).unwrap();
    let record = read_json(&path.join("private/record.json"));
    assert_eq!(record["assets"][0]["job"]["mirrorRear"], true);
    assert_eq!(record["assets"][0]["job"]["rearPatches"], patches);
    assert_eq!(
        record["assets"][0]["job"]["output"]["graphHash"],
        graph_hash_for_job(&rear)
    );
    let public = read_json(&path.join("delivery/manifest.json")).to_string();
    assert!(!public.contains("mirrorRear") && !public.contains("rearPatches"));
}
