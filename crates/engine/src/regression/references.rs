use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{Rgb, Rgba};

fn fixture(image: DynamicImage, format: ImageFormat) -> String {
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, format).unwrap();
    STANDARD.encode(bytes.into_inner())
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
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, mut batch) = project(folder.path());
    let db = &engine.studio;
    let data = fixture(DynamicImage::new_rgb8(20, 30), ImageFormat::Jpeg);
    let source = import_reference(db, &pid, "private.jpg", &data, true).unwrap();
    batch.reference_id = Some(source.id.clone());
    db.enqueue_batch(&pid, batch).unwrap();
    let job = db.claim_next(&pid, true).unwrap().unwrap();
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
        assert_eq!(graph["75:80"]["inputs"]["image"], json!(["76", 0]));
        reply(socket, json!({"prompt_id":id,"node_errors":{}}));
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
    });
    let mut unknown = false;
    let run = Run::new(db, &pid, &job, port, false);
    let prompt = client
        .submit(&run, Some(png), &mut unknown)
        .unwrap()
        .unwrap();
    db.submitted(&pid, &job.id, &prompt, port).unwrap();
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
