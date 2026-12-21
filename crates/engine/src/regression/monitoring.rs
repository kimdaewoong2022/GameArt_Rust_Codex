use super::*;
use std::sync::mpsc;

fn reply(listener: &TcpListener, method: &str, payload: Value) -> Value {
    let (mut socket, _) = listener.accept().unwrap();
    let (route, body) = request(&socket);
    assert!(route.starts_with(method), "{route} expected {method}");
    let text = payload.to_string();
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
    .unwrap();
    body
}

fn remote(job: &Job, id: &str) -> Value {
    json!([0,id,graph::build(job,None).unwrap(),{
        "gameart_job_id":job.id,"gameart_attempt":job.attempt,"create_time":100
    }])
}

fn active_case() -> (
    tempfile::TempDir,
    Engine,
    String,
    Job,
    TcpListener,
    u16,
    String,
) {
    let folder = tempfile::tempdir().unwrap();
    let (engine, pid, job) = attempt(folder.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let id = Uuid::new_v4().to_string();
    engine.studio.submitted(&pid, &job.id, &id, port).unwrap();
    (folder, engine, pid, job, listener, port, id)
}

#[test]
fn scoped_interrupt_matches_only_our_running_uuid_on_an_exclusive_instance() {
    let (_folder, engine, pid, job, listener, port, id) = active_case();
    let db = &engine.studio;
    db.cancel_job(&pid, &job.id).unwrap();
    let entry = remote(&job, &id);
    let expected = id.clone();
    let server = thread::spawn(move || {
        reply(&listener, "GET /history/", json!({}));
        reply(
            &listener,
            "GET /queue ",
            json!({"queue_running":[entry],"queue_pending":[]}),
        );
        assert_eq!(
            reply(&listener, "POST /interrupt ", json!({})),
            json!({"prompt_id":expected})
        );
        reply(
            &listener,
            "GET /history/",
            json!({expected:{
                "prompt":entry,"status":{"status_str":"error","completed":false,
                "messages":[["execution_interrupted",{"timestamp":200}]]}
            }}),
        );
    });
    let run = Run::new(db, &pid, &job, port, true);
    let client = Local::new(port).unwrap();
    assert!(
        client
            .monitor(&run, &id, &mut true, None)
            .unwrap()
            .is_none()
    );
    server.join().unwrap();
    let final_job = db.job(&pid, &job.id).unwrap();
    assert_eq!(final_job.state, "cancelled");
    assert!(final_job.output.is_none());
}

#[test]
fn pending_delete_does_not_touch_other_prompts_and_rechecks_queue() {
    let (_folder, engine, pid, job, listener, port, id) = active_case();
    engine.studio.cancel_job(&pid, &job.id).unwrap();
    let entry = remote(&job, &id);
    let expected = id.clone();
    let server = thread::spawn(move || {
        let other = json!([0, "someone-else", {}, {}]);
        reply(&listener, "GET /history/", json!({}));
        reply(
            &listener,
            "GET /queue ",
            json!({"queue_running":[other],"queue_pending":[entry]}),
        );
        assert_eq!(
            reply(&listener, "POST /queue ", json!({})),
            json!({"delete":[expected]})
        );
        for _ in 0..2 {
            reply(&listener, "GET /history/", json!({}));
            reply(
                &listener,
                "GET /queue ",
                json!({"queue_running":[other],"queue_pending":[]}),
            );
        }
    });
    let run = Run::new(&engine.studio, &pid, &job, port, false);
    assert!(
        Local::new(port)
            .unwrap()
            .monitor(&run, &id, &mut true, None)
            .unwrap()
            .is_none()
    );
    server.join().unwrap();
    assert_eq!(engine.studio.job(&pid, &job.id).unwrap().state, "cancelled");
}

#[test]
fn duplicate_or_foreign_owner_is_never_cancelled() {
    for duplicate in [false, true] {
        let (_folder, engine, pid, job, listener, port, id) = active_case();
        engine.studio.cancel_job(&pid, &job.id).unwrap();
        let mut entry = remote(&job, &id);
        if !duplicate {
            entry[3]["gameart_job_id"] = json!("unrelated");
        }
        let pending = if duplicate {
            json!([entry.clone()])
        } else {
            json!([])
        };
        let server = thread::spawn(move || {
            reply(&listener, "GET /history/", json!({}));
            reply(
                &listener,
                "GET /queue ",
                json!({"queue_running":[entry],"queue_pending":pending}),
            );
        });
        let run = Run::new(&engine.studio, &pid, &job, port, true);
        let mut unknown = true;
        let err = Local::new(port)
            .unwrap()
            .monitor(&run, &id, &mut unknown, None)
            .unwrap_err();
        assert!(unknown && err.to_string().contains("소유권"));
        server.join().unwrap();
    }
}

#[test]
fn shared_server_finishing_during_cancel_quarantines_without_interrupt() {
    let (_folder, engine, pid, job, listener, port, id) = active_case();
    engine.studio.cancel_job(&pid, &job.id).unwrap();
    let entry = remote(&job, &id);
    let expected = id.clone();
    let server = thread::spawn(move || {
        reply(&listener, "GET /history/", json!({}));
        reply(
            &listener,
            "GET /queue ",
            json!({"queue_running":[entry],"queue_pending":[]}),
        );
        reply(
            &listener,
            "GET /history/",
            json!({expected:{
                "prompt":entry,"status":{"completed":true,"status_str":"success"}
            }}),
        );
    });
    let run = Run::new(&engine.studio, &pid, &job, port, false);
    assert!(
        Local::new(port)
            .unwrap()
            .monitor(&run, &id, &mut true, None)
            .unwrap()
            .is_none()
    );
    server.join().unwrap();
    let final_job = engine.studio.job(&pid, &job.id).unwrap();
    assert_eq!(final_job.progress.unwrap().stage, "quarantine");
    assert!(final_job.output.is_none());
}

#[test]
fn websocket_filters_stale_progress_and_disconnect_recovers_from_history() {
    let (_folder, engine, pid, job, listener, port, id) = active_case();
    let entry = remote(&job, &id);
    let expected = id.clone();
    let file = format!("{}_{}_00001_.png", job.id, job.attempt);
    let (check, ready) = mpsc::channel();
    let (resume, go) = mpsc::channel();
    let server = thread::spawn(move || {
        let mut ws = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        reply(&listener, "GET /history/", json!({}));
        reply(
            &listener,
            "GET /queue ",
            json!({"queue_running":[entry],"queue_pending":[]}),
        );
        for (kind, data) in [
            (
                "execution_start",
                json!({"prompt_id":expected,"timestamp":comfy::now_ms()-20}),
            ),
            ("executing", json!({"prompt_id":expected,"node":"77:64"})),
            (
                "progress",
                json!({"prompt_id":expected,"node":"77:64","value":2,"max":4}),
            ),
            (
                "progress",
                json!({"prompt_id":"unrelated","node":"77:64","value":4,"max":4}),
            ),
            (
                "progress",
                json!({"prompt_id":expected,"node":"77:64","value":1,"max":4}),
            ),
            (
                "progress",
                json!({"prompt_id":expected,"node":"77:66","value":3,"max":4}),
            ),
        ] {
            ws.send(tungstenite::Message::text(
                json!({"type":kind,"data":data}).to_string(),
            ))
            .unwrap();
        }
        check.send(()).unwrap();
        go.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(ws);
        reply(
            &listener,
            "GET /history/",
            json!({expected:{
                "prompt":entry,"status":{"completed":true,"status_str":"success",
                "messages":[["execution_start",{"timestamp":120}],["execution_success",{"timestamp":2120}]]},
                "outputs":{"78":{"images":[{"filename":file,"subfolder":"gameart","type":"output"}]}}
            }}),
        );
    });
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let run = Run::new(&engine.studio, &pid, &job, port, false);
            let events = run.connect().unwrap();
            Local::new(port)
                .unwrap()
                .monitor(&run, &id, &mut true, Some(events))
                .unwrap()
        });
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        let mut saw_sample = false;
        for _ in 0..40 {
            let state = engine.studio.job(&pid, &job.id).unwrap();
            if state
                .progress
                .is_some_and(|p| p.stage == "sampling" && p.done == 2 && p.total == 4)
            {
                saw_sample = true;
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        resume.send(()).unwrap();
        assert!(saw_sample && worker.join().unwrap().is_some());
    });
    server.join().unwrap();
    let times = engine.studio.job(&pid, &job.id).unwrap().timings;
    assert_eq!(times["queue"], 20);
    assert_eq!(times["load"] + times["inference"], 2000);
}

#[test]
fn resume_uses_existing_load_boundary_and_only_history() {
    let (folder, engine, pid, job, listener, port, id) = active_case();
    engine.studio.running(&pid, &job.id).unwrap();
    engine
        .studio
        .set_timing(&pid, &job.id, "load", 310)
        .unwrap();
    drop(engine);
    let engine = Engine::open(folder.path()).unwrap();
    let db = &engine.studio;
    db.pause_queue(&pid, false).unwrap();
    let (resumed, stored, source) = db.recoverable(&pid).unwrap().unwrap();
    assert_eq!((stored.as_str(), source), (id.as_str(), port));
    db.resume(&pid, &job.id).unwrap();
    let entry = remote(&job, &id);
    let expected = id.clone();
    let file = format!("{}_{}_00001_.png", job.id, job.attempt);
    let server = thread::spawn(move || {
        reply(
            &listener,
            "GET /history/",
            json!({expected:{
                "prompt":entry,"status":{"completed":true,"status_str":"success",
                "messages":[["execution_start",{"timestamp":120}],["execution_success",{"timestamp":2120}]]},
                "outputs":{"78":{"images":[{"filename":file,"subfolder":"gameart","type":"output"}]}}
            }}),
        );
    });
    let run = Run::new(db, &pid, &resumed, port, false);
    assert!(
        Local::new(port)
            .unwrap()
            .monitor(&run, &id, &mut true, None)
            .unwrap()
            .is_some()
    );
    server.join().unwrap();
    let resumed = db.job(&pid, &job.id).unwrap();
    assert_eq!(resumed.attempt, job.attempt);
    assert_eq!(resumed.timings["queue"], 20);
    assert_eq!(resumed.timings["load"], 310);
    assert_eq!(resumed.timings["inference"], 1690);
}

#[test]
fn slow_history_does_not_block_pause_or_snapshot_and_oom_is_categorized() {
    let (_folder, engine, pid, job, listener, port, id) = active_case();
    let entry = remote(&job, &id);
    let expected = id.clone();
    let (arrived, ready) = mpsc::channel();
    let server = thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        assert!(request(&stream).0.starts_with("GET /history/"));
        arrived.send(()).unwrap();
        thread::sleep(Duration::from_millis(1250));
        let body=json!({expected:{"prompt":entry,"status":{"completed":false,"status_str":"error",
            "messages":[["execution_error",{"exception_type":"torch.cuda.OutOfMemoryError","exception_message":"CUDA out of memory"}]]}}}).to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let db = &engine.studio;
    thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let run = Run::new(db, &pid, &job, port, false);
            let mut unknown = true;
            let err = Local::new(port)
                .unwrap()
                .monitor(&run, &id, &mut unknown, None)
                .unwrap_err();
            assert!(!unknown && err.to_string().starts_with("GPU_OOM"));
            db.fail(&pid, &job.id, &err.to_string(), unknown).unwrap();
        });
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        let start = Instant::now();
        db.pause_queue(&pid, true).unwrap();
        let snapshot = db.snapshot(&pid).unwrap();
        let elapsed = start.elapsed();
        println!(
            "pause_snapshot_ms={} delayed_history_ms=1250",
            elapsed.as_millis()
        );
        assert!(snapshot.paused && elapsed < Duration::from_secs(1) && !worker.is_finished());
    });
    server.join().unwrap();
    assert_eq!(db.job(&pid, &job.id).unwrap().state, "failed");
}
