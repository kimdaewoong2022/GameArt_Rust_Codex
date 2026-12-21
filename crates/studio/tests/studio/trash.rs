use super::*;
use std::{sync::mpsc, time::Duration};

#[test]
fn trash_survives_reopen_and_backup_without_exposing_the_promoted_copy() {
    let (root, studio, pid) = open();
    let j = finish(&studio, &pid, batch("real"));
    let source = promote(&studio, &pid, &j.id);
    let original = studio.image_path(&pid, &j.id).unwrap();
    let previous = fs::read(&original).unwrap();
    let key = format!("asset:{}", j.id);
    let rights = studio.record_rights(&pid, &j.id, approval(&key)).unwrap();
    let derived = Batch {
        reference_id: Some(source.id.clone()),
        ..batch("real")
    };
    assert!(studio.preview(&pid, &derived).is_ok());
    studio.trash_asset(&pid, &j.id).unwrap();
    assert!(studio.trash_asset(&pid, &j.id).is_err());
    let hidden = studio.snapshot(&pid).unwrap().jobs.remove(0);
    assert_eq!(hidden.state, "succeeded");
    assert_eq!(hidden.sequence, j.sequence + 1);
    let timestamp = hidden.trashed_at.unwrap();
    assert_eq!(
        serde_json::to_value(&hidden).unwrap()["trashedAt"],
        timestamp
    );
    assert_eq!(fs::read(&original).unwrap(), previous);
    assert!(studio.review_asset(&pid, &j.id, approved()).is_err());
    assert!(studio.reviews(&pid, &j.id).is_err());
    assert!(studio.rights(&pid, &j.id).is_err());
    assert!(studio.record_rights(&pid, &j.id, approval(&key)).is_err());
    assert!(studio.references(&pid).unwrap().is_empty());
    assert!(studio.reference(&pid, &source.id).is_err());
    assert!(studio.reference_path(&pid, &source.id).is_err());
    assert!(studio.derive_reference(&pid, &j.id).is_err());
    assert!(studio.preview(&pid, &derived).is_err());
    assert!(studio.enqueue_batch(&pid, derived.clone()).is_err());
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    assert_eq!(studio.job(&pid, &j.id).unwrap().trashed_at, Some(timestamp));
    let backup = studio.backup_project(&pid).unwrap();
    let copy = studio.restore_project(&backup.id).unwrap().id;
    assert_eq!(
        studio.job(&copy, &j.id).unwrap().trashed_at,
        Some(timestamp)
    );
    assert!(studio.references(&copy).unwrap().is_empty());
    studio.restore_asset(&copy, &j.id).unwrap();
    assert_eq!(studio.references(&copy).unwrap()[0].id, source.id);
    assert_eq!(studio.job(&pid, &j.id).unwrap().trashed_at, Some(timestamp));
    studio.restore_asset(&pid, &j.id).unwrap();
    assert!(studio.restore_asset(&pid, &j.id).is_err());
    assert_eq!(
        studio.job(&pid, &j.id).unwrap().sequence,
        hidden.sequence + 1
    );
    assert_eq!(studio.rights(&pid, &j.id).unwrap(), rights);
    assert_eq!(
        studio.reviews(&pid, &j.id).unwrap()[0].input.status,
        "approved"
    );
    assert_eq!(studio.derive_reference(&pid, &j.id).unwrap().id, source.id);
    assert!(studio.preview(&pid, &derived).is_ok());
}

#[test]
fn corrupted_missing_or_replaced_media_stay_in_trash() {
    let (root, studio, pid) = open();
    let j = finish(&studio, &pid, batch("real"));
    let source = promote(&studio, &pid, &j.id);
    let original = studio.image_path(&pid, &j.id).unwrap();
    let reference = studio.reference_path(&pid, &source.id).unwrap();
    let bytes = fs::read(&original).unwrap();
    studio.trash_asset(&pid, &j.id).unwrap();
    fs::write(&original, b"bad").unwrap();
    assert!(studio.restore_asset(&pid, &j.id).is_err());
    fs::remove_file(&original).unwrap();
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    assert!(studio.restore_asset(&pid, &j.id).is_err());
    assert!(studio.backup_project(&pid).is_err());
    fs::write(&original, &bytes).unwrap();
    fs::write(&reference, b"bad").unwrap();
    assert!(studio.restore_asset(&pid, &j.id).is_err());
    assert!(studio.job(&pid, &j.id).unwrap().trashed_at.is_some());
    fs::write(reference, bytes).unwrap();
    studio.restore_asset(&pid, &j.id).unwrap();
    assert!(studio.job(&pid, &j.id).unwrap().trashed_at.is_none());
}

#[test]
fn protect_sources_of_queued_retryable_or_finished_derivatives_and_revisions() {
    let (_root, studio, pid) = open();
    let j = finish(&studio, &pid, batch("real"));
    let source = promote(&studio, &pid, &j.id);
    let request = Batch {
        reference_id: Some(source.id),
        ..batch("real")
    };
    studio.enqueue_batch(&pid, request).unwrap();
    assert!(studio.trash_asset(&pid, &j.id).is_err());
    let child = claim(&studio, &pid);
    assert!(studio.trash_asset(&pid, &j.id).is_err());
    studio
        .fail(&pid, &child.id, "SERVER_OFFLINE", false)
        .unwrap();
    assert!(studio.trash_asset(&pid, &j.id).is_err());
    studio.retry_job(&pid, &child.id).unwrap();
    studio.cancel_job(&pid, &child.id).unwrap();
    studio.trash_asset(&pid, &j.id).unwrap();
    studio.restore_asset(&pid, &j.id).unwrap();
    studio
        .review_asset(
            &pid,
            &j.id,
            ReviewInput {
                status: "revision".into(),
                notes: "장비 위치".into(),
                ..approved()
            },
        )
        .unwrap();
    let correction = Batch {
        revision_of: Some(j.id.clone()),
        ..batch("real")
    };
    studio.trash_asset(&pid, &j.id).unwrap();
    assert!(studio.preview(&pid, &correction).is_err());
    assert!(studio.enqueue_batch(&pid, correction.clone()).is_err());
    studio.restore_asset(&pid, &j.id).unwrap();
    let revision = finish(&studio, &pid, correction);
    assert!(studio.trash_asset(&pid, &j.id).is_err());
    let child_source = promote(&studio, &pid, &revision.id);
    let derived = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(child_source.id),
            ..batch("real")
        },
    );
    assert!(studio.trash_asset(&pid, &revision.id).is_err());
    studio.trash_asset(&pid, &derived.id).unwrap();
    assert!(studio.trash_asset(&pid, &revision.id).is_err());
}

#[test]
fn trash_never_crosses_project_boundaries_or_modifies_simulations() {
    let (_root, studio, pid) = open();
    let j = finish(&studio, &pid, batch("real"));
    let other = studio.create_project(input()).unwrap();
    assert!(studio.trash_asset(&other.id, &j.id).is_err());
    assert!(studio.trash_asset(&pid, "../escape").is_err());
    studio.trash_asset(&pid, &j.id).unwrap();
    assert!(studio.restore_asset(&other.id, &j.id).is_err());
    assert!(studio.job(&pid, &j.id).unwrap().trashed_at.is_some());
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    let sim = claim(&studio, &pid);
    assert!(studio.trash_asset(&pid, &sim.id).is_err());
    studio.simulated(&pid, &sim.id).unwrap();
    assert!(studio.trash_asset(&pid, &sim.id).is_err());
    let active = studio.snapshot(&pid).unwrap().jobs;
    assert!(active[1].trashed_at.is_none());
    assert_eq!(active[1].state, "simulated");
}

#[test]
fn final_publication_check_and_trash_are_serialized() {
    let (_root, studio, pid) = open();
    let jid = finish(&studio, &pid, batch("real")).id;
    let barrier = Barrier::new(2);
    let (send, recv) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            barrier.wait();
            send.send(studio.trash_asset(&pid, &jid)).unwrap();
        });
        studio
            .with_publication_lock(&pid, || -> Result<()> {
                barrier.wait();
                assert!(matches!(
                    recv.recv_timeout(Duration::from_millis(100)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ));
                assert!(studio.job(&pid, &jid)?.trashed_at.is_none());
                Ok(())
            })
            .unwrap()
            .unwrap();
        recv.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
    });
    assert!(studio.job(&pid, &jid).unwrap().trashed_at.is_some());
    assert!(
        studio
            .with_publication_lock(&pid, || studio.rights(&pid, &jid))
            .unwrap()
            .is_err()
    );
}

#[test]
fn v5_restore_and_migration_keep_old_candidates_and_record_distinct_trash_cycles() {
    let (root, studio, pid) = open();
    let j = finish(&studio, &pid, batch("real"));
    let path = studio.project_dir(&pid).unwrap().join("project.sqlite");
    drop(studio);
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch("DROP VIEW trashed_assets; DROP TABLE asset_trash; PRAGMA user_version=5;")
        .unwrap();
    drop(old);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let old = studio.job(&pid, &j.id).unwrap();
    assert!(old.trashed_at.is_none());
    assert_eq!(
        old.output.as_ref().unwrap().sha256,
        j.output.as_ref().unwrap().sha256
    );
    for _ in 0..2 {
        studio.trash_asset(&pid, &j.id).unwrap();
        studio.restore_asset(&pid, &j.id).unwrap();
    }
    let conn = rusqlite::Connection::open(path).unwrap();
    let resolved: i64 = conn
        .query_row(
            "SELECT count(*) FROM asset_trash WHERE job_id=?1 AND restored_at IS NOT NULL",
            [j.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(resolved, 2);
    assert!(
        !conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn enqueue_and_trash_can_never_commit_a_dangling_reference() {
    let (_root, studio, pid) = open();
    let j = finish(&studio, &pid, batch("real"));
    let source = promote(&studio, &pid, &j.id);
    let request = Batch {
        reference_id: Some(source.id),
        ..batch("real")
    };
    let barrier = Barrier::new(2);
    let (enqueued, trashed) = thread::scope(|scope| {
        let submit = scope.spawn(|| {
            barrier.wait();
            studio.enqueue_batch(&pid, request)
        });
        barrier.wait();
        let trashed = studio.trash_asset(&pid, &j.id);
        (submit.join().unwrap().is_ok(), trashed.is_ok())
    });
    assert_ne!(enqueued, trashed);
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs[0].trashed_at.is_some(), trashed);
    assert_eq!(jobs.len(), if enqueued { 2 } else { 1 });
}
