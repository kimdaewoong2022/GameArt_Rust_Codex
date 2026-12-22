use std::{
    collections::HashSet,
    fs,
    sync::{Arc, Barrier},
    thread,
};

use gameart_studio::*;
use sha2::{Digest, Sha256};
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

#[path = "studio/continuity.rs"]
mod continuity;
#[path = "studio/identity.rs"]
mod identity;
#[path = "studio/project_style.rs"]
mod project_style;
#[path = "studio/reductions.rs"]
mod reductions;
#[path = "studio/trash.rs"]
mod trash;

fn input() -> ProjectInput {
    ProjectInput {
        name: "씨앗 등대".into(),
        genre: "모험".into(),
        aspect: "1:1".into(),
        style: Style {
            style_reference_id: None,
            secondary_style_reference_id: None,
            palette_strength: 0,
            use_style_swatches: false,
            technique: String::new(),
            palette: "황동".into(),
            line: "가는 선".into(),
            detail: "중간".into(),
            lighting: "일출".into(),
            exclusions: "로고".into(),
        },
    }
}

fn open() -> (TempDir, Studio, String) {
    let root = tempdir().unwrap();
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let pid = studio.create_project(input()).unwrap().id;
    (root, studio, pid)
}

#[test]
fn unreadable_projects_are_isolated_without_touching_them_or_blocking_restore() {
    let (root, studio, good) = open();
    let backup = studio.backup_project(&good).unwrap();
    let broken = studio.create_project(input()).unwrap().id;
    let malformed = studio.create_project(input()).unwrap().id;
    let damaged = studio.project_dir(&broken).unwrap().join("project.sqlite");
    let invalid = studio
        .project_dir(&malformed)
        .unwrap()
        .join("project.sqlite");
    let base = root.path().join("게임 아트 작업실");
    let missing = Uuid::new_v4().to_string();
    drop(studio);
    fs::create_dir(base.join(&missing)).unwrap();
    let bad = b"damaged test project";
    fs::write(&damaged, bad).unwrap();
    rusqlite::Connection::open(&invalid)
        .unwrap()
        .execute("UPDATE style_revisions SET input_json='{}'", [])
        .unwrap();
    let studio = Studio::open(&base).unwrap();
    assert_eq!(studio.projects().unwrap()[0].id, good);
    assert_eq!(studio.unavailable_projects().len(), 3);
    for id in [&broken, &missing, &malformed] {
        assert!(studio.unavailable_projects().contains_key(id));
        assert!(studio.snapshot(id).is_err());
        assert!(studio.save_project(id, input()).is_err());
    }
    assert_eq!(fs::read(&damaged).unwrap(), bad);
    assert!(!base.join(&missing).join("project.sqlite").exists());
    let recovered = studio.restore_project(&backup.id).unwrap();
    assert_ne!(recovered.id, good);
    assert_eq!(studio.projects().unwrap().len(), 2);
    studio.enqueue_batch(&good, batch("simulation")).unwrap();
    assert_eq!(claim(&studio, &good).mode, "simulation");
}

#[test]
fn newer_project_does_not_block_others_or_open_for_writes() {
    let (root, studio, good) = open();
    let future = studio.create_project(input()).unwrap().id;
    let path = studio.project_dir(&future).unwrap().join("project.sqlite");
    drop(studio);
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 999)
        .unwrap();
    let bytes = fs::read(&path).unwrap();
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    assert_eq!(studio.projects().unwrap().len(), 1);
    assert_eq!(studio.projects().unwrap()[0].id, good);
    assert_eq!(studio.unsupported_projects().get(&future), Some(&999));
    assert!(matches!(
        studio.save_project(&future, input()),
        Err(Error::UnsupportedSchema(999))
    ));
    studio.enqueue_batch(&good, batch("simulation")).unwrap();
    assert_eq!(claim(&studio, &good).mode, "simulation");
    drop(studio);
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

fn batch(mode: &str) -> Batch {
    Batch {
        project_style: false,
        low_memory: false,
        batch_id: Uuid::new_v4().to_string(),
        portrait_crop: None,
        identity: None,
        face_mask: None,
        mirror_rear: false,
        rear_patches: vec![],
        version: 1,
        kind: "character".into(),
        mode: mode.into(),
        prompt: "  A keeper. ".into(),
        width: 1024,
        height: 1024,
        views: vec!["".into()],
        seeds: vec![u64::MAX.to_string()],
        excluded: vec![],
        trend_ids: vec![],
        reference_id: None,
        parent_job_id: None,
        revision_of: None,
        locks: Default::default(),
        scene: Default::default(),
    }
}

fn claim(studio: &Studio, pid: &str) -> Job {
    studio.claim_next(pid, true).unwrap().unwrap()
}

#[test]
fn preview_exact_seeds_ordinals_and_prompt() {
    let mut request = batch("simulation");
    request.views = vec![" Front. ".into(), "Left.".into(), "Back.".into()];
    request.seeds.push("0".into());
    request.excluded = vec![1, 4];
    let plan = preview_batch(&request).unwrap();
    assert_eq!(plan.len(), 6);
    assert_eq!(plan[0].prompt, "A keeper. Front.");
    assert_eq!(plan[0].seed, "18446744073709551615");
    assert_eq!(plan[5].seed, "0");
    assert_eq!(
        plan.iter()
            .filter(|c| c.selected)
            .map(|c| c.index)
            .collect::<Vec<_>>(),
        [0, 2, 3, 5]
    );

    let (_root, studio, pid) = open();
    studio.enqueue_batch(&pid, request.clone()).unwrap();
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 4);
    for (i, job) in [0, 2, 3, 5].into_iter().zip(jobs) {
        assert_eq!(job.seed, plan[i].seed);
        assert_eq!(job.prompt, plan[i].prompt);
    }
    request.excluded = (0..6).collect();
    assert!(preview_batch(&request).unwrap().iter().all(|c| !c.selected));
    assert!(studio.enqueue_batch(&pid, request).is_err());
}

#[test]
fn reject_invalid_batches_without_partial_inserts() {
    let (_root, studio, pid) = open();
    for seed in ["", "00", "+1", "-1", "0.1", "18446744073709551616"] {
        let mut b = batch("real");
        b.seeds = vec![seed.into()];
        assert!(studio.enqueue_batch(&pid, b).is_err());
    }
    for b in [
        Batch {
            width: u32::MAX,
            ..batch("real")
        },
        Batch {
            width: 513,
            ..batch("real")
        },
        Batch {
            width: 1536,
            height: 1536,
            ..batch("real")
        },
        Batch {
            version: 2,
            ..batch("real")
        },
        Batch {
            excluded: vec![1],
            ..batch("real")
        },
        Batch {
            views: vec![],
            ..batch("real")
        },
        Batch {
            prompt: "가".repeat(4001),
            ..batch("real")
        },
        Batch {
            seeds: (0..101).map(|i| i.to_string()).collect(),
            ..batch("real")
        },
        batch("other"),
    ] {
        assert!(studio.enqueue_batch(&pid, b).is_err());
    }
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
}

#[test]
fn previous_style_and_exact_duplicate_survive_restart() {
    let (root, studio, pid) = open();
    let base = root.path().join("게임 아트 작업실");
    assert!(matches!(Studio::open(&base), Err(Error::Locked)));
    let b = batch("simulation");
    studio.enqueue_batch(&pid, b.clone()).unwrap();
    let mut next = input();
    next.style.palette = "이끼".into();
    assert_eq!(studio.save_project(&pid, next).unwrap().version, 2);
    studio.pause_queue(&pid, true).unwrap();
    drop(studio);

    let studio = Studio::open(&base).unwrap();
    assert_eq!(studio.projects().unwrap()[0].style.palette, "이끼");
    let history = studio.style_history(&pid).unwrap();
    assert_eq!((history[0].version, history[1].version), (2, 1));
    assert_eq!(history[1].style.palette, "황동");
    studio.enqueue_batch(&pid, b.clone()).unwrap();
    let revised = Batch {
        prompt: "new".into(),
        ..b
    };
    assert!(studio.enqueue_batch(&pid, revised).is_err());
    let snapshot = studio.snapshot(&pid).unwrap();
    assert!(snapshot.paused);
    assert_eq!(snapshot.project.version, 2);
    assert_eq!(snapshot.jobs.len(), 1);
    assert_eq!(snapshot.jobs[0].version, 1);
    assert_eq!(snapshot.jobs[0].prompt, "A keeper.");
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    assert_eq!(studio.snapshot(&pid).unwrap().jobs.len(), 2);
}

#[test]
fn concurrent_enqueue_and_claim_are_idempotent() {
    let (_root, studio, pid) = open();
    let studio = Arc::new(studio);
    let b = Batch {
        seeds: vec!["1".into(), "2".into()],
        ..batch("simulation")
    };
    let gate = Arc::new(Barrier::new(4));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let (studio, pid, request, gate) =
                (studio.clone(), pid.clone(), b.clone(), gate.clone());
            thread::spawn(move || {
                gate.wait();
                studio.enqueue_batch(&pid, request).unwrap();
                studio.claim_next(&pid, false).unwrap()
            })
        })
        .collect();
    let claims = threads
        .into_iter()
        .filter_map(|t| t.join().unwrap())
        .count();
    assert_eq!(claims, 1);
    assert_eq!(studio.snapshot(&pid).unwrap().jobs.len(), 2);
}

#[test]
fn queue_fifo_pause_cancel_and_individual_retry() {
    let (_root, studio, pid) = open();
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    studio.pause_queue(&pid, true).unwrap();
    assert!(studio.claim_next(&pid, false).unwrap().is_none());
    studio.pause_queue(&pid, false).unwrap();
    let first = studio.claim_next(&pid, false).unwrap().unwrap();
    assert_eq!(first.id, jobs[1].id);
    assert_eq!(studio.job(&pid, &jobs[0].id).unwrap().attempt, 0);
    assert!(studio.claim_next(&pid, false).unwrap().is_none());
    studio.cancel_job(&pid, &jobs[0].id).unwrap();
    assert!(studio.retry_job(&pid, &jobs[0].id).is_err());
    assert!(studio.cancel_job(&pid, &first.id).is_err());
    assert!(studio.submitted(&pid, &first.id, "some-id", 8188).is_err());
    studio.pause_queue(&pid, true).unwrap();
    studio.fail(&pid, &first.id, "test", false).unwrap();
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
    studio.retry_job(&pid, &first.id).unwrap();
    assert!(studio.retry_job(&pid, &first.id).is_err());
    studio.pause_queue(&pid, false).unwrap();
    let retry = claim(&studio, &pid);
    assert_eq!(retry.id, first.id);
    assert_eq!(retry.attempt, 2);
    assert!(retry.sequence > first.sequence);
    assert!(retry.error.is_none());
    studio.simulated(&pid, &retry.id).unwrap();
    assert!(studio.image_path(&pid, &retry.id).is_err());
    let finished = studio.job(&pid, &retry.id).unwrap();
    assert_eq!(finished.state, "simulated");
    assert!(finished.output.is_none());
    assert_eq!(claim(&studio, &pid).id, jobs[2].id);
}

#[test]
fn nfr02_restarts_during_fortieth_of_one_hundred_simulations() {
    let (root, studio, pid) = open();
    let request = Batch {
        seeds: (0..100).map(|i| i.to_string()).collect(),
        ..batch("simulation")
    };
    studio.enqueue_batch(&pid, request.clone()).unwrap();
    let mut completed = HashSet::new();
    for _ in 0..39 {
        let job = claim(&studio, &pid);
        studio.simulated(&pid, &job.id).unwrap();
        assert!(completed.insert(job.id));
    }
    let interrupted = claim(&studio, &pid);
    assert_eq!(interrupted.seed, "39");
    drop(studio);

    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    studio.enqueue_batch(&pid, request).unwrap();
    while let Some(job) = studio.claim_next(&pid, false).unwrap() {
        assert_eq!(job.attempt, if job.id == interrupted.id { 2 } else { 1 });
        studio.simulated(&pid, &job.id).unwrap();
        assert!(completed.insert(job.id));
    }
    let snapshot = studio.snapshot(&pid).unwrap();
    assert_eq!(snapshot.jobs.len(), 100);
    assert_eq!(completed.len(), 100);
    assert!(
        snapshot
            .jobs
            .iter()
            .all(|j| j.state == "simulated" && j.output.is_none())
    );
}

#[test]
fn ambiguous_submissions_are_never_automatically_repeated() {
    let (root, studio, pid) = open();
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let first = claim(&studio, &pid);
    studio
        .fail(&pid, &first.id, "SUBMIT_UNKNOWN", true)
        .unwrap();
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let second = claim(&studio, &pid);
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    for id in [first.id, second.id] {
        let j = studio.job(&pid, &id).unwrap();
        assert_eq!(j.state, "needs_review");
        assert!(j.error.unwrap().contains("SUBMIT_UNKNOWN"));
        assert!(studio.retry_job(&pid, &id).is_err());
        assert!(studio.resume(&pid, &id).is_err());
    }
    assert!(studio.recoverable(&pid).unwrap().is_none());
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
}

#[test]
fn missing_history_after_restart_does_not_loop() {
    let (root, studio, pid) = open();
    let base = root.path().join("게임 아트 작업실");
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let jid = claim(&studio, &pid).id;
    studio.submitted(&pid, &jid, "test-id", 8188).unwrap();
    studio.running(&pid, &jid).unwrap();
    drop(studio);
    let studio = Studio::open(&base).unwrap();
    assert!(studio.recoverable(&pid).unwrap().is_some());
    studio.resume(&pid, &jid).unwrap();
    studio.fail(&pid, &jid, "SUBMIT_UNKNOWN", true).unwrap();
    drop(studio);
    let studio = Studio::open(&base).unwrap();
    assert!(studio.recoverable(&pid).unwrap().is_none());
    assert!(studio.resume(&pid, &jid).is_err());
    assert!(studio.retry_job(&pid, &jid).is_err());
}

#[test]
fn disconnect_or_storage_full_waits_for_manual_resume_of_known_prompt_only() {
    let (root, studio, pid) = open();
    let base = root.path().join("게임 아트 작업실");
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let jid = claim(&studio, &pid).id;
    studio.submitted(&pid, &jid, "known-id", 8188).unwrap();
    studio.fail(&pid, &jid, "SERVER_OFFLINE", true).unwrap();
    drop(studio);
    let studio = Studio::open(&base).unwrap();
    for code in ["SERVER_OFFLINE", "STORAGE_FULL"] {
        assert!(studio.snapshot(&pid).unwrap().paused);
        assert!(studio.recoverable(&pid).unwrap().is_none());
        assert!(studio.resume(&pid, &jid).is_err());
        assert!(studio.retry_job(&pid, &jid).is_err());
        studio.pause_queue(&pid, false).unwrap();
        assert!(studio.claim_next(&pid, true).unwrap().is_none());
        let (job, prompt, port) = studio.recoverable(&pid).unwrap().unwrap();
        assert_eq!(job.error.as_deref(), Some(code));
        assert_eq!(job.attempt, 1);
        assert_eq!((prompt.as_str(), port), ("known-id", 8188));
        studio.resume(&pid, &jid).unwrap();
        studio.saving(&pid, &jid).unwrap();
        if code == "SERVER_OFFLINE" {
            studio.fail(&pid, &jid, "STORAGE_FULL", true).unwrap();
        }
    }
    fs::write(studio.image_path(&pid, &jid).unwrap(), b"mock-media").unwrap();
    studio.succeed(&pid, &jid, output()).unwrap();
    assert_eq!(studio.job(&pid, &jid).unwrap().attempt, 1);
}

#[test]
fn sqlite_capacity_error_maps_to_storage_full() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA max_page_count=2; CREATE TABLE test(data BLOB);")
        .unwrap();
    let error = conn
        .execute("INSERT INTO test VALUES (zeroblob(100000))", [])
        .unwrap_err();
    assert!(matches!(Error::from(error), Error::StorageFull));
    assert!(matches!(
        Error::from(std::io::Error::from(std::io::ErrorKind::StorageFull)),
        Error::StorageFull
    ));
}

fn output() -> Output {
    Output {
        sha256: "0".repeat(64),
        width: 1024,
        height: 1024,
        model_hash: "a".repeat(64),
        graph_hash: "f".repeat(64),
        server_version: "test".into(),
        elapsed_ms: 800,
    }
}

fn approved() -> ReviewInput {
    ReviewInput {
        actor: "검수자".into(),
        status: "approved".into(),
        checklist: vec!["눈높이".into()],
        notes: "".into(),
    }
}

#[test]
fn interrupted_save_recovers_by_prompt_without_a_new_submission() {
    let (root, studio, pid) = open();
    let base = root.path().join("게임 아트 작업실");
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let jid = claim(&studio, &pid).id;
    assert!(studio.simulated(&pid, &jid).is_err());
    assert!(studio.saving(&pid, &jid).is_err());
    studio.submitted(&pid, &jid, "known-id", 8200).unwrap();
    studio.saving(&pid, &jid).unwrap();
    assert!(studio.succeed(&pid, &jid, output()).is_err());
    let path = studio.image_path(&pid, &jid).unwrap();
    // Stub an already committed media file. The engine tests cover PNG decoding and hashing.
    fs::write(&path, b"mock-media").unwrap();
    assert!(studio.review_asset(&pid, &jid, approved()).is_err());
    drop(studio);

    let studio = Studio::open(&base).unwrap();
    studio.pause_queue(&pid, true).unwrap();
    assert!(studio.recoverable(&pid).unwrap().is_none());
    studio.pause_queue(&pid, false).unwrap();
    let (original, prompt_id, port) = studio.recoverable(&pid).unwrap().unwrap();
    assert_eq!((prompt_id.as_str(), port), ("known-id", 8200));
    assert_eq!(original.id, jid);
    assert_eq!(original.attempt, 1);
    studio.resume(&pid, &jid).unwrap();
    studio.saving(&pid, &jid).unwrap();
    assert!(
        studio
            .succeed(
                &pid,
                &jid,
                Output {
                    width: 100,
                    ..output()
                }
            )
            .is_err()
    );
    studio.succeed(&pid, &jid, output()).unwrap();
    assert_eq!(
        studio.job(&pid, &jid).unwrap().output.unwrap().elapsed_ms,
        800
    );
    assert!(studio.succeed(&pid, &jid, output()).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"mock-media");
    assert!(studio.reviews(&pid, &jid).unwrap().is_empty());
    for invalid in [
        ReviewInput {
            checklist: vec![],
            ..approved()
        },
        ReviewInput {
            status: "rejected".into(),
            ..approved()
        },
        ReviewInput {
            actor: " ".into(),
            ..approved()
        },
        ReviewInput {
            status: "other".into(),
            ..approved()
        },
    ] {
        assert!(studio.review_asset(&pid, &jid, invalid).is_err());
    }
    studio.review_asset(&pid, &jid, approved()).unwrap();
    let revision = ReviewInput {
        status: "revision".into(),
        notes: "발끝이 잘림".into(),
        ..approved()
    };
    studio.review_asset(&pid, &jid, revision).unwrap();
    drop(studio);
    let studio = Studio::open(&base).unwrap();
    let reviews = studio.reviews(&pid, &jid).unwrap();
    assert_eq!(reviews.len(), 2);
    assert_eq!(reviews[1].input.status, "approved");
    assert_eq!(
        serde_json::to_value(&reviews[0]).unwrap()["status"],
        "revision"
    );
    assert_eq!(studio.job(&pid, &jid).unwrap().state, "succeeded");
    drop(studio);
    fs::remove_file(path).unwrap();
    let studio = Studio::open(&base).unwrap();
    let missing = studio.job(&pid, &jid).unwrap();
    assert_eq!(missing.state, "needs_review");
    assert!(missing.error.unwrap().contains("OUTPUT_MISSING"));
    assert!(studio.recoverable(&pid).unwrap().is_none());
    assert!(studio.review_asset(&pid, &jid, approved()).is_err());
}

#[test]
fn paths_reject_escape_and_other_projects() {
    let (_root, studio, pid) = open();
    let other = studio.create_project(input()).unwrap().id;
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let jid = claim(&studio, &pid).id;
    assert!(studio.image_path(&other, &jid).is_err());
    assert!(studio.saving(&other, &jid).is_err());
    assert!(studio.job(&other, &jid).is_err());
    assert!(studio.project_dir("../outside").is_err());
    assert!(studio.staging_dir(&format!("../{pid}")).is_err());
    assert!(studio.image_path(&pid, "../escape.png").is_err());
    let path = studio.image_path(&pid, &jid).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(matches!(
        studio.image_path(&pid, &jid),
        Err(Error::UnsafePath)
    ));
}

fn trend() -> TrendInput {
    TrendInput {
        url: "https://example.org/design/texture".into(),
        published_at: None,
        summary: "질감을 강조한 배경".into(),
        features: "종이 섬유, 황동색 빛".into(),
        usage: "텍스트 기획 참고".into(),
        evidence: "직접 정리한 색감 설명만 사용".into(),
    }
}

#[test]
fn trends_are_dated_and_bound_to_their_own_project_and_job_recipe() {
    let (root, studio, pid) = open();
    let other = studio.create_project(input()).unwrap().id;
    let original = studio.add_trend(&pid, trend()).unwrap().remove(0);
    let selected = vec![original.id.clone()];
    let request = Batch {
        trend_ids: selected.clone(),
        ..batch("simulation")
    };
    assert!(studio.enqueue_batch(&other, request.clone()).is_err());
    assert!(
        studio
            .enqueue_batch(
                &pid,
                Batch {
                    trend_ids: vec![original.id.clone(), original.id.clone()],
                    ..request.clone()
                }
            )
            .is_err()
    );
    studio.enqueue_batch(&pid, request).unwrap();
    studio
        .add_trend(
            &pid,
            TrendInput {
                published_at: Some("2024-02-29".into()),
                ..trend()
            },
        )
        .unwrap();
    drop(studio);

    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let cards = studio.list_trends(&pid).unwrap();
    assert_eq!(cards.len(), 2);
    assert_eq!(cards[0].input.published_at.as_deref(), Some("2024-02-29"));
    assert_eq!(cards[1].input.published_at, None);
    assert_eq!(cards[1].collected_at, original.collected_at);
    assert!(cards[1].collected_at > 0);
    assert_eq!(
        serde_json::to_value(&cards[1]).unwrap()["summary"],
        original.input.summary
    );
    assert!(studio.list_trends(&other).unwrap().is_empty());
    assert_eq!(claim(&studio, &pid).trend_ids, selected);
}

#[test]
fn trends_reject_invalid_dates_and_provenance() {
    let (_root, studio, pid) = open();
    for card in [
        TrendInput {
            url: "file:///tmp/a".into(),
            ..trend()
        },
        TrendInput {
            url: "https://user:secret@example.org".into(),
            ..trend()
        },
        TrendInput {
            url: "javascript:untrusted".into(),
            ..trend()
        },
        TrendInput {
            published_at: Some("2026-02-29".into()),
            ..trend()
        },
        TrendInput {
            published_at: Some("2026-4-5".into()),
            ..trend()
        },
        TrendInput {
            evidence: " ".into(),
            ..trend()
        },
    ] {
        assert!(studio.add_trend(&pid, card).is_err());
    }
    assert!(studio.list_trends(&pid).unwrap().is_empty());
}

#[test]
fn migration_keeps_existing_jobs_and_enqueue_is_atomic_on_db_error() {
    let (root, studio, pid) = open();
    let database = studio.project_dir(&pid).unwrap().join("project.sqlite");
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    drop(studio);
    let conn = rusqlite::Connection::open(&database).unwrap();
    conn.execute_batch(
        "DROP VIEW trashed_assets; DROP TABLE asset_trash;
         DROP TABLE lineage; DROP TABLE reference_origins; DROP TABLE rights_reviews;
         DROP TABLE resolutions; DROP TABLE attempt_metrics; DROP TABLE reductions;
         ALTER TABLE recipes DROP COLUMN reference_id;
         DROP TABLE reference_images; DROP TABLE trends; PRAGMA user_version=1;",
    )
    .unwrap();
    drop(conn);

    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let saved = fs::read_dir(database.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("before-v1-")
                && path.extension().is_some_and(|s| s == "sqlite")
        })
        .expect("missing pre-migration database");
    let old =
        rusqlite::Connection::open_with_flags(saved, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |r| r.get::<_, usize>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        old.query_row("SELECT count(*) FROM jobs", [], |r| r.get::<_, usize>(0))
            .unwrap(),
        1
    );
    assert_eq!(studio.add_trend(&pid, trend()).unwrap().len(), 1);
    let conn = rusqlite::Connection::open(&database).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER simulate_write_error BEFORE INSERT ON jobs WHEN new.ordinal=1
         BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
    )
    .unwrap();
    let request = Batch {
        seeds: vec!["0".into(), "1".into()],
        ..batch("simulation")
    };
    assert!(studio.enqueue_batch(&pid, request.clone()).is_err());
    assert_eq!(studio.snapshot(&pid).unwrap().jobs.len(), 1);
    conn.execute_batch("DROP TRIGGER simulate_write_error;")
        .unwrap();
    studio.enqueue_batch(&pid, request).unwrap();
    assert_eq!(studio.snapshot(&pid).unwrap().jobs.len(), 3);
}

// The engine tests decoding. The studio tests the byte-for-byte storage contract.
const STUB_PNG: &[u8] = b"\x89PNG\r\n\x1a\nnormalized fixture";

fn import_reference(studio: &Studio, pid: &str) -> Reference {
    let hash = format!("{:x}", Sha256::digest(STUB_PNG));
    studio
        .register_reference(pid, "해안 마을.jpg", 1024, 768, &hash, true, STUB_PNG)
        .unwrap()
}

#[test]
fn reference_recipe_survives_restart_reuse_and_retry() {
    let (root, studio, pid) = open();
    let reference = import_reference(&studio, &pid);
    assert!(reference.rights_confirmed);
    assert_eq!(reference.name, "해안 마을.jpg");
    let path = studio.reference_path(&pid, &reference.id).unwrap();
    assert_eq!(
        path,
        studio
            .project_dir(&pid)
            .unwrap()
            .join("refs")
            .join(format!("{}.png", reference.id))
    );
    assert_eq!(fs::read(path).unwrap(), STUB_PNG);
    let mut request = batch("real");
    request.reference_id = Some(reference.id.clone());
    request.seeds.push("42".into());
    assert_eq!(studio.preview_batch(&pid, &request).unwrap().len(), 2);
    studio.enqueue_batch(&pid, request.clone()).unwrap();
    let first = claim(&studio, &pid);
    assert_eq!(first.reference_id, request.reference_id);
    studio.fail(&pid, &first.id, "test", false).unwrap();
    drop(studio);

    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let stored = studio.references(&pid).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].sha256, reference.sha256);
    assert_eq!(stored[0].created_at, reference.created_at);
    assert_eq!((stored[0].width, stored[0].height), (1024, 768));
    studio.enqueue_batch(&pid, request.clone()).unwrap();
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 2);
    assert!(jobs.iter().all(|j| j.reference_id == request.reference_id));
    request.reference_id = None;
    assert!(studio.enqueue_batch(&pid, request).is_err());
    studio.retry_job(&pid, &first.id).unwrap();
    let retry = claim(&studio, &pid);
    assert_eq!(retry.id, first.id);
    assert_eq!(retry.reference_id, Some(reference.id));
    assert_eq!(retry.attempt, 2);
}

#[test]
fn unconfirmed_missing_or_foreign_references_are_rejected() {
    let (_root, studio, pid) = open();
    let other = studio.create_project(input()).unwrap().id;
    let reference = import_reference(&studio, &pid);
    let rid = &reference.id;
    let request = Batch {
        reference_id: Some(rid.clone()),
        ..batch("simulation")
    };
    assert!(studio.references(&other).unwrap().is_empty());
    assert!(studio.reference(&other, rid).is_err());
    assert!(studio.reference_path(&other, rid).is_err());
    assert!(studio.preview_batch(&other, &request).is_err());
    assert!(studio.enqueue_batch(&other, request.clone()).is_err());
    assert!(studio.reference_path(&pid, "../escape.png").is_err());
    let invalid = Batch {
        reference_id: Some("../escape".into()),
        ..request.clone()
    };
    assert!(preview_batch(&invalid).is_err());
    let path = studio.reference_path(&pid, rid).unwrap();
    let conn = rusqlite::Connection::open(studio.project_dir(&pid).unwrap().join("project.sqlite"))
        .unwrap();
    conn.execute(
        "UPDATE reference_images SET rights_confirmed=0 WHERE id=?1",
        [rid],
    )
    .unwrap();
    assert!(studio.reference(&pid, rid).is_err());
    assert!(studio.references(&pid).unwrap().is_empty());
    assert!(studio.preview_batch(&pid, &request).is_err());
    assert!(studio.enqueue_batch(&pid, request.clone()).is_err());
    conn.execute(
        "UPDATE reference_images SET rights_confirmed=1 WHERE id=?1",
        [rid],
    )
    .unwrap();
    studio.enqueue_batch(&pid, request.clone()).unwrap();
    let job = claim(&studio, &pid);
    studio.fail(&pid, &job.id, "test", false).unwrap();
    fs::write(&path, b"").unwrap();
    assert!(studio.reference_path(&pid, rid).is_err());
    fs::remove_file(&path).unwrap();
    assert!(studio.retry_job(&pid, &job.id).is_err());
    assert!(
        studio
            .preview_batch(&pid, &request)
            .unwrap_err()
            .to_string()
            .contains("REFERENCE_MISSING")
    );
    assert!(
        studio
            .enqueue_batch(
                &pid,
                Batch {
                    batch_id: Uuid::new_v4().to_string(),
                    ..request
                }
            )
            .is_err()
    );
    fs::create_dir(path).unwrap();
    assert!(matches!(
        studio.reference_path(&pid, rid),
        Err(Error::UnsafePath)
    ));
}

#[test]
fn invalid_imports_leave_no_files_or_records() {
    let (_root, studio, pid) = open();
    let hash = format!("{:x}", Sha256::digest(STUB_PNG));
    let attempt = |name: &str, sha: &str, rights: bool| {
        studio.register_reference(&pid, name, 1024, 768, sha, rights, STUB_PNG)
    };
    assert!(attempt("sample.png", &hash, false).is_err());
    assert!(attempt("sample.png", &"0".repeat(64), true).is_err());
    for name in ["", "..", "../out.png", r"C:\file.png", "name\n.png"] {
        assert!(attempt(name, &hash, true).is_err());
    }
    let project = studio.project_dir(&pid).unwrap();
    let conn = rusqlite::Connection::open(project.join("project.sqlite")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER fail_import BEFORE INSERT ON reference_images
         BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
    )
    .unwrap();
    assert!(attempt("sample.png", &hash, true).is_err());
    assert!(studio.references(&pid).unwrap().is_empty());
    for folder in ["refs", "staging"] {
        assert_eq!(fs::read_dir(project.join(folder)).unwrap().count(), 0);
    }
}

#[test]
fn reference_bounds_reject_excessive_dimensions_and_aspects_without_overflow() {
    for (width, height) in [(8192, 512), (2048, 8192), (4096, 4096)] {
        validate_reference_size(width, height).unwrap();
    }
    for (width, height) in [
        (1, 0),
        (0, 0),
        (u32::MAX, u32::MAX),
        (8193, 1024),
        (4096, 4097),
        (511, 8192),
    ] {
        assert!(validate_reference_size(width, height).is_err());
    }
}

#[test]
fn v2_text_recipes_remain_idempotent_after_reference_migration() {
    let (root, studio, pid) = open();
    let database = studio.project_dir(&pid).unwrap().join("project.sqlite");
    let request = batch("simulation");
    assert!(
        serde_json::to_value(&request)
            .unwrap()
            .get("referenceId")
            .is_none()
    );
    studio.enqueue_batch(&pid, request.clone()).unwrap();
    drop(studio);
    let conn = rusqlite::Connection::open(database).unwrap();
    conn.execute_batch(
        "DROP VIEW trashed_assets; DROP TABLE asset_trash;
         DROP TABLE lineage; DROP TABLE reference_origins; DROP TABLE rights_reviews;
         DROP TABLE resolutions; DROP TABLE attempt_metrics; DROP TABLE reductions;
         ALTER TABLE recipes DROP COLUMN reference_id;
         DROP TABLE reference_images; PRAGMA user_version=2;",
    )
    .unwrap();
    drop(conn);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    studio.enqueue_batch(&pid, request).unwrap();
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].reference_id, None);
    import_reference(&studio, &pid);
}

#[test]
fn cancellation_fences_saving_and_late_progress() {
    let (root, studio, pid) = open();
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let j = claim(&studio, &pid);
    let jid = &j.id;
    studio.record_prompt(&pid, jid, "known", 8188).unwrap();
    assert!(studio.submitted(&pid, jid, "changed", 8188).is_err());
    studio.submitted(&pid, jid, "known", 8188).unwrap();
    studio.running(&pid, jid).unwrap();
    let start = studio.attempt_started(&pid, jid).unwrap();
    studio.set_timing(&pid, jid, "load", 123).unwrap();
    studio
        .update_progress(&pid, jid, 1, "sampling", 2, 4)
        .unwrap();
    assert!(
        studio
            .update_progress(&pid, jid, 0, "sampling", 3, 4)
            .is_err()
    );
    assert!(
        studio
            .update_progress(&pid, jid, 1, "sampling", 5, 4)
            .is_err()
    );
    studio.cancel_job(&pid, jid).unwrap();
    assert!(studio.cancel_requested(&pid, jid).unwrap());
    assert!(studio.saving(&pid, jid).is_err());
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let (pending, prompt, port) = studio.recoverable(&pid).unwrap().unwrap();
    assert_eq!((prompt.as_str(), port), ("known", 8188));
    assert_eq!(pending.progress.unwrap().done, 2);
    assert_eq!(pending.timings["load"], 123);
    assert_eq!(studio.attempt_started(&pid, jid).unwrap(), start);
    studio.resume(&pid, jid).unwrap();
    assert!(studio.cancel_requested(&pid, jid).unwrap());
    studio.cancelled(&pid, jid).unwrap();
    assert!(
        studio
            .update_progress(&pid, jid, 1, "sampling", 4, 4)
            .is_err()
    );
    let result = studio.job(&pid, jid).unwrap();
    assert_eq!(result.state, "cancelled");
    assert!(result.output.is_none());
}

#[test]
fn user_can_only_reconcile_known_remote_or_abandon_without_resubmit() {
    let (_root, studio, pid) = open();
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    let jid = claim(&studio, &pid).id;
    studio.record_prompt(&pid, &jid, "original", 8188).unwrap();
    studio.fail(&pid, &jid, "SUBMIT_UNKNOWN", true).unwrap();
    assert!(studio.recoverable(&pid).unwrap().is_none());
    assert!(
        studio
            .resolve_job(&pid, &jid, "retry_check", "", "")
            .is_err()
    );
    assert!(
        studio
            .resolve_job(&pid, &jid, "retry", "tester", "충돌")
            .is_err()
    );
    studio
        .resolve_job(&pid, &jid, "retry_check", "tester", "서버 재연결")
        .unwrap();
    let (job, remote, port) = studio.recoverable(&pid).unwrap().unwrap();
    assert_eq!(job.attempt, 1);
    assert_eq!(studio.remote(&pid, &jid).unwrap(), Some((remote, port)));
    studio
        .resolve_job(&pid, &jid, "abandon", "tester", "결과 제외")
        .unwrap();
    assert!(studio.recoverable(&pid).unwrap().is_none());
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
    assert!(studio.retry_job(&pid, &jid).is_err());
    assert_eq!(studio.job(&pid, &jid).unwrap().state, "cancelled");
}

#[test]
fn oom_reduction_is_a_new_job_and_keeps_original_settings() {
    let (_root, studio, pid) = open();
    let mut original = batch("real");
    original.locks.insert("hair".into(), "silver".into());
    original.views = vec!["Front.".into()];
    studio.enqueue_batch(&pid, original).unwrap();
    let j = claim(&studio, &pid);
    assert!(studio.reduced_job(&pid, &j.id, 768, 768).is_err());
    studio.fail(&pid, &j.id, "GPU_OOM", false).unwrap();
    assert!(studio.reduced_job(&pid, &j.id, 1024, 1024).is_err());
    assert!(studio.reduced_job(&pid, &j.id, 513, 768).is_err());
    let child = studio.reduced_job(&pid, &j.id, 768, 768).unwrap();
    assert_eq!(child.reduced_from.as_deref(), Some(j.id.as_str()));
    assert_ne!(child.id, j.id);
    assert_eq!(child.prompt, j.prompt);
    assert_eq!(child.seed, j.seed);
    assert_eq!(child.width, 768);
    assert_eq!(studio.job(&pid, &j.id).unwrap().width, 1024);
}

#[test]
fn mixed_batch_scopes_crop_and_face_mask_to_portraits_after_restart_and_oom_reduction() {
    let (root, studio, pid) = open();
    let reference = import_reference(&studio, &pid);
    let crop = PortraitCrop {
        x: 200,
        y: 64,
        size: 384,
    };
    let mask = FaceMask {
        cx: 480,
        cy: 460,
        rx: 185,
        ry: 210,
    };
    let request = Batch {
        reference_id: Some(reference.id.clone()),
        views: vec![
            "Full-body front view, facing the viewer.".into(),
            "Head and shoulders portrait with a gentle smile.".into(),
        ],
        portrait_crop: Some(crop),
        face_mask: Some(mask),
        ..batch("real")
    };
    let mut legacy = serde_json::to_value(&request).unwrap();
    let saved = legacy.as_object_mut().unwrap().remove("faceMask").unwrap();
    assert_eq!(saved, serde_json::to_value(mask).unwrap());
    let previous: Batch = serde_json::from_value(legacy.clone()).unwrap();
    assert!(previous.face_mask.is_none());
    assert_eq!(serde_json::to_value(previous).unwrap(), legacy);
    let plan = studio.preview(&pid, &request).unwrap();
    studio.enqueue_batch(&pid, request).unwrap();
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    for (combo, expected_crop) in plan.iter().zip([None, Some(crop)]) {
        let j = claim(&studio, &pid);
        assert_eq!(j.prompt, combo.prompt);
        assert_eq!(j.portrait_crop, expected_crop);
        assert_eq!(j.face_mask, expected_crop.map(|_| mask));
        studio.fail(&pid, &j.id, "GPU_OOM", false).unwrap();
        if j.face_mask.is_some() {
            assert!(studio.reduced_job(&pid, &j.id, 768, 512).is_err());
        }
        let reduced = studio.reduced_job(&pid, &j.id, 768, 768).unwrap();
        assert_eq!(reduced.reference_id.as_deref(), Some(reference.id.as_str()));
        assert_eq!(reduced.prompt, j.prompt);
        assert_eq!(reduced.portrait_crop, expected_crop);
        assert_eq!(reduced.face_mask, j.face_mask);
        assert_eq!(reduced.view, j.view);
        studio.cancel_job(&pid, &reduced.id).unwrap();
        studio.pause_queue(&pid, false).unwrap();
        if j.face_mask.is_some() {
            studio.retry_job(&pid, &j.id).unwrap();
            assert_eq!(claim(&studio, &pid).face_mask, Some(mask));
        }
    }
}

// Exercise durable recipe and review logic using an engine stub. The real engine
// validates complete PNG data before publishing the original.
fn finish(studio: &Studio, pid: &str, b: Batch) -> Job {
    studio.enqueue_batch(pid, b).unwrap();
    finish_next(studio, pid)
}

fn finish_next(studio: &Studio, pid: &str) -> Job {
    let j = claim(studio, pid);
    studio
        .submitted(pid, &j.id, &Uuid::new_v4().to_string(), 8188)
        .unwrap();
    studio.saving(pid, &j.id).unwrap();
    let bytes = [STUB_PNG, j.id.as_bytes()].concat();
    fs::write(studio.image_path(pid, &j.id).unwrap(), &bytes).unwrap();
    studio
        .succeed(
            pid,
            &j.id,
            Output {
                sha256: format!("{:x}", Sha256::digest(bytes)),
                width: j.width,
                height: j.height,
                ..output()
            },
        )
        .unwrap();
    studio.job(pid, &j.id).unwrap()
}

fn promote(studio: &Studio, pid: &str, jid: &str) -> Reference {
    studio.review_asset(pid, jid, approved()).unwrap();
    studio.derive_reference(pid, jid).unwrap()
}

#[test]
fn approved_parents_and_revision_feedback_are_immutable_across_reopen() {
    let (root, studio, pid) = open();
    let mut b = batch("real");
    b.locks
        .insert("orientation".into(), "lantern on left hip".into());
    let first = finish(&studio, &pid, b);
    assert!(studio.derive_reference(&pid, &first.id).is_err());
    let reference = promote(&studio, &pid, &first.id);
    assert_eq!(reference.parent_job_id.as_deref(), Some(first.id.as_str()));
    assert_eq!(
        studio.derive_reference(&pid, &first.id).unwrap().id,
        reference.id
    );
    let mut plan = Batch {
        reference_id: Some(reference.id.clone()),
        ..batch("real")
    };
    plan.locks.insert("orientation".into(), "right".into());
    assert!(studio.preview(&pid, &plan).is_err());
    plan.locks.clear();
    plan.parent_job_id = Some(Uuid::new_v4().to_string());
    assert!(studio.enqueue_batch(&pid, plan.clone()).is_err());
    plan.parent_job_id = None;
    let derived = finish(&studio, &pid, plan);
    assert_eq!(derived.locks, first.locks);
    assert_eq!(derived.parent_job_id.as_deref(), Some(first.id.as_str()));
    let revise = Batch {
        revision_of: Some(derived.id.clone()),
        views: vec!["Front.".into()],
        ..batch("real")
    };
    assert!(studio.preview(&pid, &revise).is_err());
    studio
        .review_asset(
            &pid,
            &derived.id,
            ReviewInput {
                status: "revision".into(),
                notes: "Include both feet.".into(),
                ..approved()
            },
        )
        .unwrap();
    let preview = studio.preview(&pid, &revise).unwrap();
    assert!(preview[0].prompt.contains("Include both feet."));
    assert!(preview[0].prompt.contains("눈높이"));
    assert!(preview[0].prompt.ends_with("Front."));
    let next = finish(&studio, &pid, revise);
    assert!(next.latest_review_status.is_none());
    assert_eq!(next.prompt, preview[0].prompt);
    assert_eq!(next.base_prompt, "  A keeper. ");
    assert_eq!(next.reference_id.as_deref(), Some(reference.id.as_str()));
    let new_reference = promote(&studio, &pid, &next.id);
    assert_ne!(new_reference.id, reference.id);
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let previous = studio.job(&pid, &derived.id).unwrap();
    assert_eq!(previous.parent_job_id.as_deref(), Some(first.id.as_str()));
    assert_eq!(previous.latest_review_status.as_deref(), Some("revision"));
    assert_eq!(
        studio.job(&pid, &next.id).unwrap().revision_of,
        Some(derived.id)
    );
}

#[test]
fn background_locks_prevent_scene_conflicts_and_wrong_kind() {
    let (_root, studio, pid) = open();
    let mut b = Batch {
        kind: "background".into(),
        ..batch("real")
    };
    b.locks.insert("camera".into(), "orthographic".into());
    b.scene.insert("time".into(), "day".into());
    b.scene.insert("playArea".into(), "lower quarter".into());
    let day = finish(&studio, &pid, b);
    let reference = promote(&studio, &pid, &day.id);
    let mut plan = Batch {
        reference_id: Some(reference.id),
        ..batch("real")
    };
    assert!(studio.preview(&pid, &plan).is_err());
    plan.kind = "background".into();
    plan.scene.insert("camera".into(), "tilted".into());
    assert!(studio.preview(&pid, &plan).is_err());
    plan.scene.remove("camera");
    plan.scene.insert("time".into(), "night".into());
    let night = finish(&studio, &pid, plan);
    assert_eq!(night.scene["time"], "night");
    assert_eq!(night.scene["playArea"], "lower quarter");
    assert!(night.prompt.contains("orthographic"));
    assert!(night.prompt.contains("night"));
}

fn approval(key: &str) -> RightsInput {
    RightsInput {
        key: key.into(),
        actor: "검토자".into(),
        scope: "delivery".into(),
        status: "approved".into(),
        origin: "테스트 원본".into(),
        evidence: "테스트 근거".into(),
        expires_at: None,
        attribution: "".into(),
    }
}

#[test]
fn rights_recompute_through_two_ancestors_and_block_revoked_sources() {
    let (_root, studio, pid) = open();
    let external = import_reference(&studio, &pid);
    let tr = studio.add_trend(&pid, trend()).unwrap().remove(0);
    let original = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(external.id.clone()),
            trend_ids: vec![tr.id],
            ..batch("real")
        },
    );
    let parent = promote(&studio, &pid, &original.id);
    let child = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(parent.id),
            ..batch("real")
        },
    );
    let child_ref = promote(&studio, &pid, &child.id);
    let third = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(child_ref.id.clone()),
            ..batch("real")
        },
    );
    studio.review_asset(&pid, &third.id, approved()).unwrap();
    let rights = studio.rights(&pid, &third.id).unwrap();
    assert_eq!(rights.sources.len(), 8);
    assert_eq!(rights.blockers.len(), 8);
    assert!(
        studio
            .record_rights(&pid, &third.id, approval("asset:foreign"))
            .is_err()
    );
    for source in &rights.sources {
        studio
            .record_rights(&pid, &third.id, approval(&source.key))
            .unwrap();
    }
    assert!(studio.rights(&pid, &third.id).unwrap().blockers.is_empty());
    let key = format!("reference:{}", external.id);
    for change in [
        RightsInput {
            expires_at: Some("2000-01-01".into()),
            ..approval(&key)
        },
        RightsInput {
            scope: "internal".into(),
            ..approval(&key)
        },
        RightsInput {
            status: "restricted".into(),
            ..approval(&key)
        },
        RightsInput {
            status: "revoked".into(),
            ..approval(&key)
        },
    ] {
        studio.record_rights(&pid, &original.id, change).unwrap();
        assert_eq!(studio.rights(&pid, &third.id).unwrap().blockers.len(), 1);
    }
    assert!(studio.reference_path(&pid, &child_ref.id).is_err());
    let restored = studio
        .record_rights(&pid, &third.id, approval(&key))
        .unwrap();
    assert!(restored.blockers.is_empty());
    let source = restored.sources.iter().find(|s| s.key == key).unwrap();
    assert_eq!(source.history.len(), 6);
    assert_eq!(source.history[1].input.status, "revoked");
    studio
        .review_asset(
            &pid,
            &original.id,
            ReviewInput {
                status: "rejected".into(),
                notes: "검토 변경".into(),
                ..approved()
            },
        )
        .unwrap();
    assert!(
        studio
            .rights(&pid, &third.id)
            .unwrap()
            .blockers
            .iter()
            .any(|s| s.contains("미채택"))
    );
}

#[test]
fn revocation_after_enqueue_and_after_reference_read_blocks_post_identity() {
    let (_root, studio, pid) = open();
    let external = import_reference(&studio, &pid);
    let original = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(external.id.clone()),
            ..batch("real")
        },
    );
    let parent = promote(&studio, &pid, &original.id);
    let request = Batch {
        reference_id: Some(parent.id.clone()),
        ..batch("real")
    };
    studio.enqueue_batch(&pid, request.clone()).unwrap();
    let j = claim(&studio, &pid);
    assert!(studio.reference_path(&pid, &parent.id).is_ok());
    let key = format!("reference:{}", external.id);
    studio
        .record_rights(
            &pid,
            &original.id,
            RightsInput {
                status: "revoked".into(),
                ..approval(&key)
            },
        )
        .unwrap();
    assert!(studio.reference_path(&pid, &external.id).is_err());
    assert!(studio.reference_path(&pid, &parent.id).is_err());
    assert!(studio.preview(&pid, &request).is_err());
    assert!(studio.record_prompt(&pid, &j.id, "remote", 8188).is_err());
    assert!(studio.remote(&pid, &j.id).unwrap().is_none());
    studio.fail(&pid, &j.id, "RIGHTS_BLOCKED", false).unwrap();
    assert!(studio.retry_job(&pid, &j.id).is_err());
    studio
        .record_rights(&pid, &original.id, approval(&key))
        .unwrap();
    studio.retry_job(&pid, &j.id).unwrap();
    assert_eq!(claim(&studio, &pid).attempt, 2);
    studio.record_prompt(&pid, &j.id, "remote", 8188).unwrap();
}

#[test]
fn duplicate_pngs_cannot_bypass_revocation_by_renaming_or_earlier_reimport() {
    let (_root, studio, pid) = open();
    let original = import_reference(&studio, &pid);
    let duplicate = import_reference(&studio, &pid);
    let source = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(original.id.clone()),
            ..batch("real")
        },
    );
    let reused = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(duplicate.id.clone()),
            ..batch("real")
        },
    );
    let promoted = promote(&studio, &pid, &reused.id);
    let key = format!("reference:{}", original.id);
    studio
        .record_rights(
            &pid,
            &source.id,
            RightsInput {
                status: "revoked".into(),
                ..approval(&key)
            },
        )
        .unwrap();
    let before = studio.references(&pid).unwrap().len();
    let result = studio.register_reference(
        &pid,
        "renamed.png",
        1024,
        768,
        &original.sha256,
        true,
        STUB_PNG,
    );
    assert!(result.unwrap_err().to_string().contains("RIGHTS_BLOCKED"));
    assert_eq!(studio.references(&pid).unwrap().len(), before);
    assert!(studio.reference_path(&pid, &duplicate.id).is_err());
    assert!(studio.reference_path(&pid, &promoted.id).is_err());
    assert!(
        studio
            .rights(&pid, &reused.id)
            .unwrap()
            .blockers
            .iter()
            .any(|m| m.contains("철회"))
    );
    studio
        .record_rights(&pid, &source.id, approval(&key))
        .unwrap();
    assert!(studio.reference_path(&pid, &duplicate.id).is_ok());
    assert!(studio.reference_path(&pid, &promoted.id).is_ok());
}
