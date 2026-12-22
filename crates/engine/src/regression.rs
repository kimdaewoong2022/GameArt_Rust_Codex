use super::*;
use gameart_studio::ReviewInput;
use image::{DynamicImage, ImageFormat};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Cursor, Read, Write},
    net::{TcpListener, TcpStream},
};
use uuid::Uuid;

fn project(dir: &Path) -> (Engine, String, Batch) {
    let engine = Engine::open(dir).unwrap();
    let pid=engine.studio.create_project(serde_json::from_value(json!({
        "name":"등대지기","genre":"어드벤처","aspect":"1:1",
        "style":{"palette":"청록","line":"잉크","detail":"중","lighting":"석양","exclusions":"글자"}
    })).unwrap()).unwrap().id;
    let batch = serde_json::from_value(json!({
        "batchId":Uuid::new_v4().to_string(),"version":1,"kind":"character",
        "mode":"real","views":[""],"seeds":[u64::MAX.to_string()],"excluded":[],
        "prompt":"a tiny lantern","width":512,"height":512
    }))
    .unwrap();
    (engine, pid, batch)
}

#[test]
fn no_actual_submission_without_verification() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, batch) = project(folder.path());
    assert!(engine.enqueue(&pid, batch).is_err());
    assert!(engine.studio.snapshot(&pid).unwrap().jobs.is_empty());
}

fn attempt(dir: &Path) -> (Engine, String, Job) {
    let (engine, pid, batch) = project(dir);
    engine.studio.enqueue_batch(&pid, batch).unwrap();
    let job = engine.studio.claim_next(&pid, true).unwrap().unwrap();
    (engine, pid, job)
}

#[test]
fn decoded_and_hash_verified_approval_gated_png() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = attempt(folder.path());
    let db = &engine.studio;
    let id = &job.id;
    db.submitted(&pid, id, &Uuid::new_v4().to_string(), 8188)
        .unwrap();
    db.saving(&pid, id).unwrap();
    let mut buf = Cursor::new(vec![]);
    DynamicImage::new_rgb8(512, 512)
        .write_to(&mut buf, ImageFormat::Png)
        .unwrap();
    let bytes = buf.into_inner();
    assert!(media::save(db, &pid, &job, &bytes[..30]).is_err());
    assert!(!db.image_path(&pid, id).unwrap().exists());
    let sha256 = media::save(db, &pid, &job, &bytes).unwrap();
    assert_eq!(media::save(db, &pid, &job, &bytes).unwrap(), sha256);
    db.succeed(
        &pid,
        id,
        Output {
            width: 512,
            height: 512,
            sha256,
            graph_hash: graph_hash(),
            model_hash: WEIGHTS[0].sha.into(),
            server_version: "test".into(),
            elapsed_ms: 10,
        },
    )
    .unwrap();
    let export = |name: &str, confirmed| {
        export_png(
            db,
            &pid,
            id,
            name,
            Proof {
                actor: "검수자",
                evidence: "자체 시험용 자료",
                rights_confirmed: confirmed,
            },
        )
    };
    assert!(export("candidate", true).is_err());
    db.review_asset(
        &pid,
        id,
        ReviewInput {
            actor: "검수자".into(),
            notes: "".into(),
            checklist: vec!["구도".into()],
            status: "approved".into(),
        },
    )
    .unwrap();
    assert!(export("candidate", false).is_err());
    let result = export("candidate", true).unwrap();
    let png = fs::read(result.join("candidate.png")).unwrap();
    assert!(image::load_from_memory(&png).is_ok());
    for key in [b"tEXt", b"zTXt", b"iTXt", b"eXIf"] {
        assert!(!png.windows(4).any(|window| window == key));
    }
    assert!(export("CANDIDATE", true).is_err());
    assert!(export("../escape", true).is_err());
    assert!(
        image_data(db, &pid, id)
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    fs::write(db.image_path(&pid, id).unwrap(), b"tampered").unwrap();
    assert!(image_data(db, &pid, id).is_err());
    assert!(export("second", true).is_err());
}

fn raw_request(socket: &TcpStream) -> (String, Vec<u8>) {
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut route = String::new();
    reader.read_line(&mut route).unwrap();
    let mut len = 0;
    loop {
        let mut line = String::new();
        assert!(reader.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
            len = n.trim().parse().unwrap();
        }
    }
    let mut buf = vec![0; len];
    reader.read_exact(&mut buf).unwrap();
    (route, buf)
}

fn request(socket: &TcpStream) -> (String, Value) {
    let (route, buf) = raw_request(socket);
    (route, serde_json::from_slice(&buf).unwrap_or_default())
}

mod delivery;
mod monitoring;
mod references;

#[test]
fn gpu_planner_only_frees_confirmed_idle_comfy_cache() {
    for (queue, idle) in [
        (json!({"queue_running":[],"queue_pending":[]}), true),
        (json!({"queue_running":[[1]],"queue_pending":[]}), false),
        (json!({"queue_running":[],"queue_pending":[[1]]}), false),
        (json!({"queue_running":[]}), false),
    ] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let client = Local::new(listener.local_addr().unwrap().port()).unwrap();
        let server = thread::spawn(move || {
            let stats = json!({"system":{"comfyui_version":"0.49.0"},"devices":[{"type":"cuda"}]});
            let mut steps = vec![("GET /system_stats ", stats), ("GET /queue ", queue)];
            if idle {
                steps.push(("POST /free ", json!({})));
            }
            for (expected, response) in steps {
                let (mut stream, _) = listener.accept().unwrap();
                let (route, body) = request(&stream);
                assert!(route.starts_with(expected));
                if expected.starts_with("POST") {
                    assert_eq!(body, json!({"unload_models":true,"free_memory":true}));
                }
                let payload = response.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                )
                .unwrap();
            }
        });
        let result = client.free_idle_models();
        if idle {
            result.unwrap();
        } else {
            assert!(result.unwrap_err().to_string().contains("대기 중인 작업"));
        }
        server.join().unwrap();
    }
}

#[test]
fn lost_submit_response_only_uses_get_for_recovery() {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = attempt(folder.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = Local::new(port).unwrap();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let (route, body) = request(&stream);
        assert!(route.starts_with("POST /prompt "));
        assert_eq!(body["prompt"]["77:73"]["inputs"]["noise_seed"], u64::MAX);
        let id = body["prompt_id"].as_str().unwrap();
        drop(stream);
        for response in [
            json!({}),
            json!({"queue_pending":[[0,id,body["prompt"],body["extra_data"]]],"queue_running":[]}),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let (route, _) = request(&stream);
            assert!(route.starts_with("GET /history/") || route.starts_with("GET /queue "));
            let payload = response.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
            .unwrap();
        }
        id.to_owned()
    });
    let mut unknown = false;
    let run = Run::new(&engine.studio, &pid, &job, port, false);
    let found = client.submit(&run, None, &mut unknown).unwrap().unwrap();
    assert_eq!(
        engine.studio.remote(&pid, &job.id).unwrap(),
        Some((found.clone(), port))
    );
    assert_eq!(found, server.join().unwrap());
}

#[test]
fn refusal_and_redirect_never_leave_loopback() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = request(&stream);
        write!(stream,"HTTP/1.1 302 Found\r\nLocation: https://example.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    });
    let client = Local::new(port).unwrap();
    assert!(
        client
            .read("/system_stats")
            .unwrap_err()
            .to_string()
            .contains("302")
    );
    server.join().unwrap();
    assert!(
        client
            .read("/system_stats")
            .unwrap_err()
            .to_string()
            .contains("SERVER_OFFLINE")
    );
}
