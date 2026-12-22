use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gameart_studio::{FaceMask, PortraitCrop, RearPatch};
use image::{Rgb, Rgba};

fn fixture(image: DynamicImage, format: ImageFormat) -> String {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).unwrap();
    STANDARD.encode(bytes.into_inner())
}

fn masked_portrait(batch: &mut Batch) {
    batch.views = vec!["Head and shoulders portrait with a surprised expression.".into()];
    batch.portrait_crop = Some(PortraitCrop {
        x: 22,
        y: 31,
        size: 128,
    });
    batch.face_mask = Some(FaceMask {
        cx: 375,
        cy: 500,
        rx: 250,
        ry: 125,
    });
}

#[test]
fn repeated_portrait_retries_once_then_requires_review() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut batch) = project(folder.path());
    let db = &engine.studio;
    let input = image::RgbImage::from_pixel(512, 512, Rgb([245; 3]));
    let data = fixture(input.into(), ImageFormat::Png);
    batch.reference_id = Some(
        import_reference(db, &pid, "face.png", &data, true)
            .unwrap()
            .id,
    );
    masked_portrait(&mut batch);
    batch
        .views
        .push("Head and shoulders portrait with a gentle smile.".into());
    db.enqueue_character_set(&pid, vec![batch]).unwrap();
    for index in 0..3 {
        let j = db.claim_next(&pid, true).unwrap().unwrap();
        super::delivery::complete(db, &pid, &j, WEIGHTS[0].sha);
        let pending = db.pending_check(&pid).unwrap().unwrap();
        let verdict = automatic::assess(db, &pid, &pending).unwrap();
        assert_eq!(
            verdict,
            (index > 0).then_some("다른 표정과 얼굴 변화가 거의 동일함")
        );
        db.record_check(&pid, &j.id, Ok(verdict)).unwrap();
    }
    let jobs = db.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 3);
    assert!(
        jobs[2]
            .quality
            .as_ref()
            .unwrap()
            .starts_with("수동 검수 필요")
    );
}

fn protected_rear(batch: &mut Batch) {
    batch.views = vec!["Full-body rear view, facing away from the viewer.".into()];
    batch.mirror_rear = true;
    batch.rear_patches = vec![
        RearPatch {
            x: 111,
            y: 114,
            w: 132,
            h: 271,
        },
        RearPatch {
            x: 231,
            y: 0,
            w: 244,
            h: 448,
        },
    ];
}

#[test]
fn rear_patches_mirror_the_verified_gear_and_use_max_feather_when_overlapping() {
    for size in [512, 256] {
        let folder = tempfile::tempdir().unwrap();
        let (engine, pid, mut batch) = project(folder.path());
        let db = &engine.studio;
        let original = image::RgbImage::from_fn(size, size, |x, y| Rgb([x as u8, y as u8, 0]));
        let expected = if size == 512 {
            original.clone()
        } else {
            image::imageops::resize(&original, 512, 512, image::imageops::FilterType::Lanczos3)
        };
        let data = fixture(original.into(), ImageFormat::Png);
        let source = import_reference(db, &pid, "staff", &data, true).unwrap();
        batch.reference_id = Some(source.id.clone());
        protected_rear(&mut batch);
        db.enqueue_batch(&pid, batch).unwrap();
        let job = db.claim_next(&pid, true).unwrap().unwrap();
        let blue = Rgb([0, 0, 255]);
        let generated = image::RgbImage::from_pixel(512, 512, blue);
        let png = STANDARD
            .decode(fixture(generated.into(), ImageFormat::Png))
            .unwrap();
        media::save(db, &pid, &job, &png).unwrap();
        let out = image::open(db.image_path(&pid, &job.id).unwrap())
            .unwrap()
            .into_rgb8();
        for (x, y, pixel) in expected.enumerate_pixels() {
            let result = out.get_pixel(511 - x, y);
            if (60..121).contains(&x) && (62..194).contains(&y)
                || (122..240).contains(&x) && (4..226).contains(&y)
            {
                assert_eq!(result, pixel);
            }
            if !((56..125).contains(&x) && (58..198).contains(&y)
                || (118..244).contains(&x) && y < 230)
            {
                assert_eq!(*result, blue);
            }
        }
        // The edge, two pixels inward, then depth 3 in *both* rectangles.
        assert_eq!(out.get_pixel(511 - 56, 100)[2], 255);
        assert_eq!(out.get_pixel(511 - 58, 100)[2], 128);
        assert_eq!(out.get_pixel(511 - 121, 100)[2], 40);
        fs::write(db.reference_path(&pid, &source.id).unwrap(), b"changed").unwrap();
        assert!(
            media::save(db, &pid, &job, &png)
                .unwrap_err()
                .to_string()
                .contains("HASH_MISMATCH")
        );
    }
}

#[test]
fn masked_save_uses_the_verified_crop_outside_the_face_even_after_restart() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut batch) = project(folder.path());
    let original = image::RgbImage::from_fn(168, 171, |x, y| Rgb([x as u8, y as u8, 0]));
    let expected = DynamicImage::ImageRgb8(original.clone())
        .crop_imm(22, 31, 128, 128)
        .resize_exact(512, 512, image::imageops::FilterType::Lanczos3)
        .into_rgb8();
    let data = fixture(original.into(), ImageFormat::Png);
    let source = import_reference(&engine.studio, &pid, "guide", &data, true).unwrap();
    batch.reference_id = Some(source.id.clone());
    masked_portrait(&mut batch);
    engine.studio.enqueue_batch(&pid, batch).unwrap();
    drop(engine);
    let engine = Engine::open(folder.path()).unwrap();
    let db = &engine.studio;
    let job = db.claim_next(&pid, true).unwrap().unwrap();
    let face = Rgb([0, 0, 255]);
    let generated = image::RgbImage::from_pixel(512, 512, face);
    let png = STANDARD
        .decode(fixture(generated.into(), ImageFormat::Png))
        .unwrap();
    let save = || media::save(db, &pid, &job, &png);
    let digest = save().unwrap();
    let result = fs::read(db.image_path(&pid, &job.id).unwrap()).unwrap();
    assert_eq!(digest, weights::hash(&result));
    let result = image::load_from_memory(&result).unwrap().into_rgb8();
    for (x, y, pixel) in result.enumerate_pixels() {
        let radius = ((x as f64 + 0.5 - 192.0) / 128.0).hypot((y as f64 + 0.5 - 256.0) / 64.0);
        if radius >= 1.0 {
            assert_eq!(pixel, expected.get_pixel(x, y));
        } else if radius <= 0.8 {
            assert_eq!(*pixel, face);
        }
    }
    assert!((100..150).contains(&result.get_pixel(307, 256)[2]));
    assert_eq!(save().unwrap(), digest);
    fs::write(db.reference_path(&pid, &source.id).unwrap(), b"changed").unwrap();
    assert!(save().unwrap_err().to_string().contains("HASH_MISMATCH"));
}

#[test]
fn registration_normalizes_stills_and_refuses_bad_inputs() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, _) = project(folder.path());
    let db = &engine.studio;
    let register = |data: &str, rights| import_reference(db, &pid, "원화", data, rights);
    let mut pixels = image::RgbaImage::new(2, 1);
    pixels.put_pixel(0, 0, Rgba([10, 45, 17, 0]));
    pixels.put_pixel(1, 0, Rgba([255, 0, 0, 128]));
    let data = fixture(pixels.into(), ImageFormat::Png);
    assert!(register(&data, false).is_err());
    for bad in ["", "bad!", &STANDARD.encode(b"not an image"), &data[..12]] {
        assert!(register(bad, true).is_err());
    }
    assert!(db.references(&pid).unwrap().is_empty());
    let source = register(&data, true).unwrap();
    let (_, bytes) = reference::checked(db, &pid, &source.id).unwrap();
    let rgb = image::load_from_memory(&bytes).unwrap().into_rgb8();
    assert_eq!(rgb.get_pixel(0, 0), &Rgb([255, 255, 255]));
    assert_eq!(rgb.get_pixel(1, 0), &Rgb([255, 127, 127]));
    for format in [ImageFormat::Jpeg, ImageFormat::WebP] {
        let data = fixture(DynamicImage::new_rgb8(15, 20), format);
        let source = register(&data, true).unwrap();
        assert_eq!((source.width, source.height), (15, 20));
        let preview = reference_image(db, &pid, &source.id).unwrap();
        assert!(preview.starts_with("data:image/png;base64,iVBORw0KGgo"));
    }
}

#[test]
fn simulation_does_not_need_a_server_and_changed_sources_are_blocked() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut batch) = project(folder.path());
    let data = fixture(DynamicImage::new_rgb8(32, 32), ImageFormat::Png);
    let source = import_reference(&engine.studio, &pid, "등대.png", &data, true).unwrap();
    batch.mode = "simulation".into();
    batch.reference_id = Some(source.id.clone());
    engine.enqueue(&pid, batch.clone()).unwrap();
    drop(engine);
    let engine = Engine::open(folder.path()).unwrap();
    assert!(engine.tick(&pid).unwrap());
    let jobs = engine.studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs[0].state, "simulated");
    assert_eq!(jobs[0].reference_id, batch.reference_id);
    let path = engine.studio.reference_path(&pid, &source.id).unwrap();
    std::fs::write(path, b"changed").unwrap();
    assert!(reference_image(&engine.studio, &pid, &source.id).is_err());
    batch.batch_id = Uuid::new_v4().to_string();
    assert!(
        engine
            .enqueue(&pid, batch)
            .unwrap_err()
            .to_string()
            .contains("HASH_MISMATCH")
    );
}

fn reply(mut socket: TcpStream, body: Value) {
    let body = body.to_string();
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

#[test]
fn edit_uploads_only_the_verified_png_and_recovers_the_matching_output() {
    verify_recovery(None);
}

#[test]
fn masked_recovery_requires_the_same_local_compositing_recipe() {
    verify_recovery(Some(masked_portrait));
}

#[test]
fn changing_a_rear_patch_rejects_previous_server_history() {
    verify_recovery(Some(protected_rear));
}

fn verify_recovery(transform: Option<fn(&mut Batch)>) {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut batch) = project(folder.path());
    let db = &engine.studio;
    let data = fixture(DynamicImage::new_rgb8(168, 168), ImageFormat::Jpeg);
    let source = import_reference(db, &pid, "private.jpg", &data, true).unwrap();
    batch.reference_id = Some(source.id.clone());
    let masked = transform.is_some();
    if let Some(apply) = transform {
        apply(&mut batch);
    }
    db.enqueue_batch(&pid, batch).unwrap();
    let job = db.claim_next(&pid, true).unwrap().unwrap();
    let expected_hash = graph_hash_for_job(&job);
    let (_, png) = reference::checked(db, &pid, &source.id).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = Local::new(port).unwrap();
    let filename = format!("{}_{}_00001_.png", job.id, job.attempt);
    let expected = filename.clone();
    let uploaded = png.clone();
    let server = thread::spawn(move || {
        let name = format!("{}.png", source.id);
        let socket = listener.accept().unwrap().0;
        let (route, body) = raw_request(&socket);
        assert!(route.starts_with("POST /upload/image "));
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("private.jpg"));
        assert!(text.contains("name=\"subfolder\"\r\n\r\ngameart"));
        assert!(text.contains("name=\"overwrite\"\r\n\r\nfalse"));
        assert!(text.contains(&format!("filename=\"{name}\"")));
        assert!(body.windows(uploaded.len()).any(|w| w == uploaded));
        reply(
            socket,
            json!({"name":name,"type":"input","subfolder":"gameart"}),
        );
        let socket = listener.accept().unwrap().0;
        let (route, body) = request(&socket);
        assert!(route.starts_with("POST /prompt "));
        let id = body["prompt_id"].as_str().unwrap();
        let graph = &body["prompt"];
        assert_eq!(graph["76"]["inputs"]["image"], format!("gameart/{name}"));
        assert_eq!(graph["75:122"]["inputs"]["pixels"], json!(["75:80", 0]));
        if masked {
            assert_eq!(graph["75:80"]["inputs"]["image"], json!(["77", 0]));
            assert_eq!(body["extra_data"]["gameart_composite"], expected_hash);
        } else {
            assert_eq!(graph["75:80"]["inputs"]["image"], json!(["76", 0]));
            assert!(body["extra_data"].get("gameart_composite").is_none());
        }
        reply(socket, json!({"prompt_id":id,"node_errors":{}}));
        for _ in 0..if masked { 2 } else { 1 } {
            let socket = listener.accept().unwrap().0;
            let (route, _) = request(&socket);
            assert!(route.starts_with(&format!("GET /history/{id} ")));
            reply(
                socket,
                json!({id:{
                    "prompt":[0,id,graph,body["extra_data"]],
                    "status":{"completed":true,"status_str":"success"},
                    "outputs":{"9":{"images":[{"type":"output","subfolder":"gameart","filename":filename}]}}
                }}),
            );
        }
    });
    let mut unknown = false;
    let run = Run::new(db, &pid, &job, port, false);
    let prompt = client
        .submit(&run, Some(png), &mut unknown)
        .unwrap()
        .unwrap();
    db.submitted(&pid, &job.id, &prompt, port).unwrap();
    if masked {
        let mut changed = db.job(&pid, &job.id).unwrap();
        if let Some(mask) = &mut changed.face_mask {
            mask.cx += 1;
        } else {
            changed.rear_patches[0].x += 1;
        }
        let other = Run::new(db, &pid, &changed, port, false);
        let err = client
            .monitor(&other, &prompt, &mut true, None)
            .unwrap_err();
        assert!(err.to_string().contains("SUBMIT_UNKNOWN"));
    }
    assert_eq!(
        client
            .monitor(&run, &prompt, &mut unknown, None)
            .unwrap()
            .unwrap(),
        expected
    );
    server.join().unwrap();
}

#[test]
fn style_upload_verifies_each_file_and_keeps_content_and_style_separate() {
    for variant in [
        "style only",
        "content and style",
        "same file",
        "tampered",
        "pair",
        "pair with content",
        "pair with shared background",
        "pair swatches",
        "pair tampered",
    ] {
        let folder = tempfile::tempdir().unwrap();
        let (engine, pid, mut batch) = project(folder.path());
        let db = &engine.studio;
        let swatches = variant == "pair swatches";
        let register = |size| {
            let image =
                image::RgbImage::from_fn(size, size, |x, y| Rgb([x as u8, y as u8, size as u8]));
            let data = fixture(image.into(), ImageFormat::Png);
            import_reference(db, &pid, "private.png", &data, true)
                .unwrap()
                .id
        };
        let style = register(32);
        let secondary = variant.starts_with("pair").then(|| register(48));
        batch.reference_id = match variant {
            "style only" | "pair" => None,
            "same file" => Some(style.clone()),
            "pair with shared background" | "pair swatches" => secondary.clone(),
            _ => Some(register(64)),
        };
        batch.version = db
            .save_project(
                &pid,
                gameart_studio::ProjectInput {
                    name: "등대지기".into(),
                    genre: "어드벤처".into(),
                    aspect: "1:1".into(),
                    style: gameart_studio::Style {
                        style_reference_id: Some(style.clone()),
                        secondary_style_reference_id: secondary.clone(),
                        use_style_swatches: swatches,
                        palette_strength: if secondary.is_some() { 63 } else { 0 },
                        ..db.style_at(&pid, 1).unwrap()
                    },
                },
            )
            .unwrap()
            .version;
        batch.project_style = true;
        db.enqueue_batch(&pid, batch).unwrap();
        assert!(
            db.claim_with_profiles(&pid, true, false, false)
                .unwrap()
                .is_none()
        );
        let job = db
            .claim_with_profiles(&pid, false, true, false)
            .unwrap()
            .unwrap();
        let content = job
            .reference_id
            .as_ref()
            .map(|rid| reference::checked(db, &pid, rid).unwrap().1);
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = Local::new(port).unwrap();
        let mut unknown = false;
        let run = Run::new(db, &pid, &job, port, false);
        if variant.ends_with("tampered") {
            fs::write(
                db.reference_path(&pid, secondary.as_ref().unwrap_or(&style))
                    .unwrap(),
                b"changed",
            )
            .unwrap();
            drop(listener);
            let err = client.submit(&run, content, &mut unknown).unwrap_err();
            assert!(err.to_string().contains("HASH_MISMATCH"));
            assert!(!unknown);
            continue;
        }
        let mut files = Vec::new();
        if let Some(rid) = job.reference_id.as_deref() {
            files.push((
                format!("{rid}.png"),
                reference::checked(db, &pid, rid).unwrap().1,
            ));
        }
        let style_name = |id: &str| {
            if swatches {
                swatch_upload_id(id)
            } else {
                id.to_owned()
            }
        };
        for rid in job.style_reference_ids() {
            let id = style_name(rid);
            if job.reference_id.as_deref() != Some(&id) {
                let bytes = reference::checked(db, &pid, rid).unwrap().1;
                let data = if swatches {
                    crate::swatches::prepare(&bytes).unwrap()
                } else {
                    bytes
                };
                files.push((format!("{id}.png"), data));
            }
        }
        assert_eq!(
            files.len(),
            match variant {
                "pair with content" | "pair swatches" => 3,
                "content and style" | "pair" | "pair with shared background" => 2,
                _ => 1,
            }
        );
        let style = style_name(&style);
        let secondary = secondary.as_deref().map(style_name);
        let expected = job.clone();
        let server = thread::spawn(move || {
            for (name, png) in files {
                let socket = listener.accept().unwrap().0;
                let (route, body) = raw_request(&socket);
                assert!(route.starts_with("POST /upload/image "));
                let text = String::from_utf8_lossy(&body);
                assert!(text.contains(&format!("filename=\"{name}\"")));
                assert!(!text.contains("private.png"));
                assert!(body.windows(png.len()).any(|part| part == png));
                reply(
                    socket,
                    json!({"name":name,"type":"input","subfolder":"gameart"}),
                );
            }
            let socket = listener.accept().unwrap().0;
            let (route, body) = request(&socket);
            assert!(route.starts_with("POST /prompt "));
            assert!(graph::matches_reference(&body["prompt"], &expected));
            let node = if expected.reference_id.is_some() {
                "82"
            } else {
                "76"
            };
            assert_eq!(
                body["prompt"][node]["inputs"]["image"],
                format!("gameart/{style}.png")
            );
            if let Some(secondary) = secondary {
                let slot = if expected.reference_id.is_some() {
                    "87"
                } else {
                    "82"
                };
                assert_eq!(
                    body["prompt"][slot]["inputs"]["image"],
                    format!("gameart/{secondary}.png")
                );
                assert_eq!(
                    body["extra_data"]["gameart_composite"],
                    graph_hash_for_job(&expected)
                );
                assert_eq!(expected.palette_strength, 63);
            }
            reply(
                socket,
                json!({"prompt_id":body["prompt_id"],"node_errors":{}}),
            );
            if variant == "pair" {
                let id = body["prompt_id"].as_str().unwrap();
                let filename = format!("{}_{}_00001_.png", expected.id, expected.attempt);
                for _ in 0..2 {
                    let socket = listener.accept().unwrap().0;
                    let (route, _) = request(&socket);
                    assert!(route.starts_with(&format!("GET /history/{id} ")));
                    reply(
                        socket,
                        json!({id:{
                            "prompt":[0,id,body["prompt"],body["extra_data"]],
                            "status":{"completed":true,"status_str":"success"},
                            "outputs":{"9":{"images":[{"type":"output","subfolder":"gameart","filename":filename}]}}
                        }}),
                    );
                }
            }
        });
        let prompt = client.submit(&run, content, &mut unknown).unwrap().unwrap();
        if variant == "pair" {
            db.submitted(&pid, &job.id, &prompt, port).unwrap();
            let mut changed = job.clone();
            changed.palette_strength -= 1;
            let other = Run::new(db, &pid, &changed, port, false);
            let err = client
                .monitor(&other, &prompt, &mut true, None)
                .unwrap_err();
            assert!(err.to_string().contains("SUBMIT_UNKNOWN"));
            assert_eq!(
                client
                    .monitor(&run, &prompt, &mut unknown, None)
                    .unwrap()
                    .unwrap(),
                format!("{}_{}_00001_.png", job.id, job.attempt)
            );
        }
        server.join().unwrap();
    }
}

#[test]
fn palette_is_applied_to_the_generated_layer_before_reinstating_protected_gear() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut batch) = project(folder.path());
    let db = &engine.studio;
    let register = |rgb| {
        let pixels = image::RgbImage::from_pixel(512, 512, Rgb(rgb));
        let data = fixture(pixels.into(), ImageFormat::Png);
        import_reference(db, &pid, "paint.png", &data, true)
            .unwrap()
            .id
    };
    let protected = [120, 90, 50];
    batch.reference_id = Some(register(protected));
    protected_rear(&mut batch);
    let primary = register([62, 95, 124]);
    let secondary = register([82, 130, 142]);
    batch.version = db
        .save_project(
            &pid,
            gameart_studio::ProjectInput {
                name: "일지".into(),
                genre: "항해".into(),
                aspect: "1:1".into(),
                style: gameart_studio::Style {
                    style_reference_id: Some(primary),
                    secondary_style_reference_id: Some(secondary.clone()),
                    palette_strength: 80,
                    ..db.style_at(&pid, 1).unwrap()
                },
            },
        )
        .unwrap()
        .version;
    batch.project_style = true;
    db.enqueue_batch(&pid, batch).unwrap();
    let job = db.claim_next(&pid, true).unwrap().unwrap();
    let blue = Rgb([100, 85, 210]);
    let original = image::RgbImage::from_pixel(512, 512, blue);
    let encoded = STANDARD
        .decode(fixture(original.into(), ImageFormat::Png))
        .unwrap();
    let corrected = apply_project_palette(db, &pid, &job, &encoded).unwrap();
    let processed = image::load_from_memory(&corrected).unwrap().into_rgb8();
    assert_ne!(processed.get_pixel(0, 0), &blue);
    assert!(media::save(db, &pid, &job, &encoded[..90]).is_err());
    let saved = media::save(db, &pid, &job, &encoded).unwrap();
    let actual = image::open(db.image_path(&pid, &job.id).unwrap())
        .unwrap()
        .into_rgb8();
    assert_eq!(actual.get_pixel(0, 0), processed.get_pixel(0, 0));
    assert_eq!(actual.get_pixel(511 - 80, 100), &Rgb(protected));
    assert_eq!(media::save(db, &pid, &job, &encoded).unwrap(), saved);
    fs::write(db.reference_path(&pid, &secondary).unwrap(), b"changed").unwrap();
    assert!(
        media::save(db, &pid, &job, &encoded)
            .unwrap_err()
            .to_string()
            .contains("HASH_MISMATCH")
    );
}

#[test]
fn upload_mismatch_never_falls_back_to_text_or_submits_a_prompt() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut job) = attempt(folder.path());
    job.reference_id = Some(Uuid::new_v4().to_string());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = Local::new(port).unwrap();
    let server = thread::spawn(move || {
        let socket = listener.accept().unwrap().0;
        assert!(raw_request(&socket).0.starts_with("POST /upload/image "));
        reply(
            socket,
            json!({"name":"../other.png","subfolder":"gameart","type":"input"}),
        );
    });
    let mut unknown = false;
    let run = Run::new(&engine.studio, &pid, &job, port, false);
    assert!(client.submit(&run, None, &mut unknown).is_err());
    assert!(client.submit(&run, Some(vec![1]), &mut unknown).is_err());
    assert!(!unknown);
    server.join().unwrap();
}

#[test]
fn wide_staff_profile_directs_only_the_visible_arm_forward() {
    for left in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let (engine, pid, _) = project(folder.path());
        let db = &engine.studio;
        let im = image::RgbImage::from_fn(416, 608, |x, y| {
            let u = if left { 415 - x } else { x };
            if ((18..102).contains(&u) && (6..65).contains(&y))
                || ((55..65).contains(&u) && (65..578).contains(&y))
                || ((155..261).contains(&x) && (100..578).contains(&y))
            {
                Rgb([70; 3])
            } else {
                Rgb([249; 3])
            }
        });
        let data = fixture(im.into(), ImageFormat::Png);
        let src = import_reference(db, &pid, "staff.png", &data, true).unwrap();
        db.enqueue_character_set(&pid, automatic::plan(db, &pid, &src.id, 1, 15).unwrap())
            .unwrap();
        let jobs = db.snapshot(&pid).unwrap().jobs;
        assert_eq!(jobs.len(), 6);
        for (i, job) in jobs.iter().enumerate() {
            assert_eq!(job.prompt.contains("spreading branches"), i == 1);
            assert_eq!(job.prompt.contains("near hand holds it"), i == 1 && left);
            assert_eq!(job.rear_patches.len(), usize::from(i == 2));
        }
    }
}

#[test]
fn automatic_single_pouch_keeps_rear_instructions_out_of_other_five_jobs() {
    for left in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let (engine, pid, _) = project(folder.path());
        let db = &engine.studio;
        let im = image::RgbImage::from_fn(416, 608, |x, y| {
            let u = if left { x } else { 415 - x };
            if (240..282).contains(&u) && (290..347).contains(&y) {
                Rgb([190, 25, 35])
            } else if (155..261).contains(&x) && (30..578).contains(&y) {
                Rgb([55, 55, 55])
            } else {
                Rgb([249, 249, 249])
            }
        });
        let data = fixture(im.into(), ImageFormat::Png);
        let src = import_reference(db, &pid, "belt.png", &data, true).unwrap();
        let batches = automatic::plan(db, &pid, &src.id, 1, 15).unwrap();
        db.enqueue_character_set(&pid, batches).unwrap();
        let jobs = db.snapshot(&pid).unwrap().jobs;
        assert_eq!(jobs.len(), 6);
        for (i, job) in jobs.iter().enumerate() {
            assert_eq!(job.mirror_rear, i == 2);
            assert_eq!(job.prompt.contains("plain fabric"), i == 2);
            assert_eq!(job.prompt.contains("retain the exact outfit"), i == 0);
            assert!(job.rear_patches.is_empty());
            assert_eq!(job.face_mask.is_some(), i >= 3);
        }
        assert!(
            jobs[2]
                .prompt
                .contains(if left { "LEFT edge" } else { "RIGHT edge" })
        );
    }
}

#[test]
fn automatic_axe_and_belt_keep_both_locks_on_every_full_body_job() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, _) = project(folder.path());
    let db = &engine.studio;
    let selected = db
        .save_project(
            &pid,
            gameart_studio::ProjectInput {
                name: "등대지기".into(),
                genre: "어드벤처".into(),
                aspect: "1:1".into(),
                style: gameart_studio::Style {
                    technique: "Gouache on paper.".into(),
                    ..db.style_at(&pid, 1).unwrap()
                },
            },
        )
        .unwrap();
    db.save_project(
        &pid,
        gameart_studio::ProjectInput {
            name: selected.name,
            genre: selected.genre,
            aspect: selected.aspect,
            style: gameart_studio::Style {
                technique: "Pixel art.".into(),
                ..selected.style
            },
        },
    )
    .unwrap();
    let im = image::RgbImage::from_fn(416, 608, |x, y| {
        if (118..159).contains(&x) && (290..347).contains(&y) {
            Rgb([190, 25, 35])
        } else if (315..388).contains(&x) && (500..568).contains(&y) {
            Rgb([130, 135, 140])
        } else if (155..261).contains(&x) && (30..578).contains(&y)
            || (342..354).contains(&x) && (300..540).contains(&y)
        {
            Rgb([55, 55, 55])
        } else {
            Rgb([249, 249, 249])
        }
    });
    let src = import_reference(
        db,
        &pid,
        "mixed.png",
        &fixture(im.into(), ImageFormat::Png),
        true,
    )
    .unwrap();
    let batches = automatic::plan(db, &pid, &src.id, selected.version, 15).unwrap();
    db.enqueue_character_set(&pid, batches).unwrap();
    let jobs = db.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 6);
    for (i, j) in jobs[..3].iter().enumerate() {
        assert_eq!(j.locks["weaponSide"], "left hand");
        assert!(j.locks["equipment"].contains("right hip"));
        assert_eq!(j.prompt.contains("behind the heel"), i == 1);
        assert_eq!(j.rear_patches.len(), usize::from(i == 2));
    }

    // Angle-specific prompts split this plan into four batches. The profile must
    // reach all of them and leave source-space geometry and per-view seeds alone.
    let low = automatic::plan_with_memory(db, &pid, &src.id, selected.version, 15, true).unwrap();
    assert_eq!(low.len(), 4);
    db.enqueue_character_set(&pid, low).unwrap();
    let both = db.snapshot(&pid).unwrap().jobs;
    assert_eq!(both.len(), 12);
    for job in &both {
        assert!(job.project_style);
        assert_eq!(job.version, selected.version);
        assert!(!job.base_prompt.contains("Art style:"));
        assert_eq!(
            job.prompt.matches("Art style: Gouache on paper.").count(),
            1
        );
        assert!(!job.prompt.contains("Pixel art"));
        let path = format!("gameart/{}.png", src.id);
        let graph = graph::build(job, Some(&path)).unwrap();
        assert_eq!(graph["75:74"]["inputs"]["text"], job.prompt);
    }
    for (i, (standard, small)) in jobs.iter().zip(&both[6..]).enumerate() {
        assert!(!standard.low_memory && small.low_memory);
        assert_eq!(
            (standard.width, standard.height),
            if i < 3 { (832, 1216) } else { (1024, 1024) }
        );
        assert_eq!(
            (small.width, small.height),
            if i < 3 { (624, 912) } else { (768, 768) }
        );
        assert_eq!(small.view, standard.view);
        assert_eq!(small.prompt, standard.prompt);
        assert_eq!(small.seed, standard.seed);
        assert_eq!(small.locks, standard.locks);
        assert_eq!(small.rear_patches, standard.rear_patches);
        assert_eq!(small.face_mask.is_some(), i >= 3);
        assert_eq!(small.face_mask, standard.face_mask);
        assert_eq!(small.portrait_crop, standard.portrait_crop);
        assert_ne!(graph_hash_for_job(standard), graph_hash_for_job(small));
        graph::validate_transform(small, src.width, src.height).unwrap();
    }
    // The rear patch cannot be used outside the original 3% aspect tolerance.
    for rear in [&both[2], &both[8]] {
        assert!(graph::validate_transform(rear, 400, 608).is_err());
    }

    // The same six transformations can share an independent style sample.
    let image = fixture(DynamicImage::new_rgb8(32, 32), ImageFormat::Png);
    let sample = import_reference(db, &pid, "sample.png", &image, true).unwrap();
    let styled = db
        .save_project(
            &pid,
            gameart_studio::ProjectInput {
                name: "등대지기".into(),
                genre: "어드벤처".into(),
                aspect: "1:1".into(),
                style: gameart_studio::Style {
                    style_reference_id: Some(sample.id.clone()),
                    ..db.style_at(&pid, selected.version).unwrap()
                },
            },
        )
        .unwrap();
    let batches = automatic::plan(db, &pid, &src.id, styled.version, 15).unwrap();
    db.enqueue_character_set(&pid, batches).unwrap();
    let after = db.snapshot(&pid).unwrap().jobs;
    assert_eq!(after.len(), 18);
    for (job, original) in after[12..].iter().zip(&jobs) {
        assert_eq!(job.style_reference_id.as_ref(), Some(&sample.id));
        assert_eq!(job.reference_id, original.reference_id);
        assert_eq!(job.face_mask, original.face_mask);
        assert_eq!(job.rear_patches, original.rear_patches);
        assert!(
            !job.prompt
                .contains("Preserve the original illustration style.")
        );
        assert!(job.prompt.contains("Image 2"));
        let graph = graph::build_with_style(
            job,
            Some(&format!("gameart/{}.png", src.id)),
            Some(&format!("gameart/{}.png", sample.id)),
        )
        .unwrap();
        assert_eq!(graph["75:74"]["inputs"]["text"], job.prompt);
    }
}

#[test]
fn low_memory_portrait_still_recognizes_a_small_change_and_protects_the_background() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut batch) = project(folder.path());
    let db = &engine.studio;
    let paper = image::RgbImage::from_pixel(512, 512, Rgb([245; 3]));
    let data = fixture(paper.into(), ImageFormat::Png);
    batch.reference_id = Some(
        import_reference(db, &pid, "face.png", &data, true)
            .unwrap()
            .id,
    );
    masked_portrait(&mut batch);
    batch.width = 768;
    batch.height = 768;
    batch.low_memory = true;
    db.enqueue_character_set(&pid, vec![batch]).unwrap();
    let j = db.claim_next(&pid, true).unwrap().unwrap();
    // 1104 pixels count as a change at 768², but would fail an unscaled 1500px test.
    let output = image::RgbImage::from_fn(768, 768, |x, y| {
        if ((265..311).contains(&x) && (372..396).contains(&y)) || x < 50 {
            Rgb([35; 3])
        } else {
            Rgb([245; 3])
        }
    });
    db.submitted(&pid, &j.id, &Uuid::new_v4().to_string(), 8188)
        .unwrap();
    db.saving(&pid, &j.id).unwrap();
    let bytes = STANDARD
        .decode(fixture(output.into(), ImageFormat::Png))
        .unwrap();
    let sha256 = media::save(db, &pid, &j, &bytes).unwrap();
    db.succeed(
        &pid,
        &j.id,
        Output {
            width: j.width,
            height: j.height,
            sha256,
            graph_hash: graph_hash_for_job(&j),
            model_hash: WEIGHTS[0].sha.into(),
            server_version: "0.49.0".into(),
            elapsed_ms: 10,
        },
    )
    .unwrap();
    let pending = db.pending_check(&pid).unwrap().unwrap();
    let saved = media::decode(&media::checked(db, &pid, &pending).unwrap(), &pending)
        .unwrap()
        .into_rgb8();
    assert_eq!(saved.get_pixel(25, 384), &Rgb([245; 3]));
    assert_eq!(saved.get_pixel(288, 384), &Rgb([35; 3]));
    assert_eq!(automatic::assess(db, &pid, &pending).unwrap(), None);
}

#[test]
fn automatic_plain_front_never_requests_a_weapon() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, _) = project(folder.path());
    let db = &engine.studio;
    let im = image::RgbImage::from_fn(416, 608, |x, y| {
        if (160..256).contains(&x) && (30..578).contains(&y) {
            Rgb([80, 80, 80])
        } else {
            Rgb([247, 247, 247])
        }
    });
    let src = import_reference(
        db,
        &pid,
        "plain.png",
        &fixture(im.into(), ImageFormat::Png),
        true,
    )
    .unwrap();
    db.enqueue_character_set(&pid, automatic::plan(db, &pid, &src.id, 1, 8302).unwrap())
        .unwrap();
    let jobs = db.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 6);
    assert!(
        jobs[..3]
            .iter()
            .all(|j| !j.prompt.to_lowercase().contains("weapon"))
    );
}
