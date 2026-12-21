//! End-to-end persistence tests. Every filesystem target lives inside its own TempDir.
use std::{collections::HashSet, fs, path::Path, process::Command};

use gameart_studio::{Batch, Job, Output, ProjectInput, ReviewInput, RightsInput, Studio};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::tempdir;
use uuid::Uuid;

fn create(base: &Path) -> (Studio, String) {
    let studio = Studio::open(base).unwrap();
    let project:ProjectInput=serde_json::from_value(json!({
        "name":"복원 시험", "genre":"모험", "aspect":"1:1",
        "style":{"palette":"파랑","line":"가는 선","detail":"중간","lighting":"낮","exclusions":"글자"}
    })).unwrap();
    let pid = studio.create_project(project).unwrap().id;
    (studio, pid)
}

fn request(mode: &str, reference: Option<String>) -> Batch {
    serde_json::from_value(json!({
        "batchId":Uuid::new_v4().to_string(),"version":1,"mode":mode,
        "kind":"character","prompt":"keeper","views":[""],"seeds":["17"],"excluded":[],
        "width":1024,"height":1024,"referenceId":reference,"locks":{"hair":"silver"}
    }))
    .unwrap()
}

fn approved(studio: &Studio, pid: &str, reference: Option<String>) -> Job {
    studio
        .enqueue_batch(pid, request("real", reference))
        .unwrap();
    let j = studio.claim_next(pid, true).unwrap().unwrap();
    studio
        .submitted(pid, &j.id, &Uuid::new_v4().to_string(), 8188)
        .unwrap();
    studio.saving(pid, &j.id).unwrap();
    // Mock engine output. Its digest depends on the job, so interchanging files fails.
    let image = [b"\x89PNG\r\n\x1a\n".as_slice(), j.id.as_bytes()].concat();
    fs::write(studio.image_path(pid, &j.id).unwrap(), &image).unwrap();
    studio
        .succeed(
            pid,
            &j.id,
            Output {
                sha256: format!("{:x}", Sha256::digest(&image)),
                width: 1024,
                height: 1024,
                model_hash: "a".repeat(64),
                graph_hash: "b".repeat(64),
                elapsed_ms: 123,
                server_version: "test".into(),
            },
        )
        .unwrap();
    studio
        .review_asset(
            pid,
            &j.id,
            ReviewInput {
                status: "approved".into(),
                checklist: vec!["머리".into()],
                actor: "검수자".into(),
                notes: String::new(),
            },
        )
        .unwrap();
    studio.job(pid, &j.id).unwrap()
}

#[test]
fn restart_after_abrupt_worker_exit_in_job_40_of_100() {
    const CHILD_BASE: &str = "GAMEART_TEST_PRIVATE_CHILD_DIR";
    if let Some(path) = std::env::var_os(CHILD_BASE) {
        // This branch runs only in the test's own dedicated subprocess. Refuse existing folders.
        let base = Path::new(&path);
        fs::create_dir(base).unwrap();
        let (studio, pid) = create(base);
        let mut b = request("simulation", None);
        b.seeds = (1..=100).map(|n| n.to_string()).collect();
        studio.enqueue_batch(&pid, b).unwrap();
        for i in 1..=40 {
            let j = studio.claim_next(&pid, false).unwrap().unwrap();
            assert_eq!(j.seed, i.to_string());
            if i == 40 {
                // No Studio drop, queue drain, or orderly app shutdown.
                std::process::exit(40);
            }
            studio.simulated(&pid, &j.id).unwrap();
        }
        unreachable!();
    }
    let root = tempdir().unwrap();
    let base = root.path().join("재시작 시험");
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "restart_after_abrupt_worker_exit_in_job_40_of_100",
        ])
        .env(CHILD_BASE, &base)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(40));
    let studio = Studio::open(&base).unwrap();
    let pid = studio.projects().unwrap().remove(0).id;
    let snapshot = studio.snapshot(&pid).unwrap();
    assert_eq!(snapshot.jobs.len(), 100);
    let mut completed: HashSet<_> = snapshot
        .jobs
        .into_iter()
        .filter(|j| j.state == "simulated")
        .map(|j| j.id)
        .collect();
    assert_eq!(completed.len(), 39);
    while let Some(j) = studio.claim_next(&pid, false).unwrap() {
        assert_eq!(j.attempt, if j.seed == "40" { 2 } else { 1 });
        studio.simulated(&pid, &j.id).unwrap();
        assert!(completed.insert(j.id));
    }
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 100);
    assert_eq!(completed.len(), 100);
    assert!(
        jobs.iter()
            .all(|j| j.state == "simulated" && j.output.is_none())
    );
}

#[test]
fn backup_restores_approved_hashes_lineage_rights_and_evidence_in_new_folder() {
    let root = tempdir().unwrap();
    let (studio, pid) = create(&root.path().join("프로젝트 목록"));
    let original = approved(&studio, &pid, None);
    let reference = studio.derive_reference(&pid, &original.id).unwrap();
    let child = approved(&studio, &pid, Some(reference.id.clone()));
    let rights = studio
        .record_rights(
            &pid,
            &child.id,
            RightsInput {
                key: format!("asset:{}", original.id),
                status: "revoked".into(),
                scope: "delivery".into(),
                actor: "검수자".into(),
                origin: "등록 기록".into(),
                evidence: "철회 시나리오".into(),
                expires_at: None,
                attribution: String::new(),
            },
        )
        .unwrap();
    let source = studio.project_dir(&pid).unwrap();
    fs::create_dir(source.join("evidence/서명 문서")).unwrap();
    fs::write(source.join("evidence/서명 문서/증빙.txt"), "복원됨").unwrap();
    let backup = studio.backup_project(&pid).unwrap();
    assert_eq!(studio.backups().unwrap()[0].id, backup.id);
    let restored = studio.restore_project(&backup.id).unwrap();
    assert_ne!(restored.id, pid);
    let dest = studio.project_dir(&restored.id).unwrap();
    assert_ne!(dest, source);
    assert_eq!(
        fs::read_to_string(dest.join("evidence/서명 문서/증빙.txt")).unwrap(),
        "복원됨"
    );
    assert!(studio.snapshot(&restored.id).unwrap().paused);
    for j in [&original, &child] {
        let restored_job = studio.job(&restored.id, &j.id).unwrap();
        assert_eq!(restored_job.parent_job_id, j.parent_job_id);
        assert_eq!(restored_job.reference_id, j.reference_id);
        assert_eq!(restored_job.locks, j.locks);
        assert_eq!(
            restored_job.latest_review_status.as_deref(),
            Some("approved")
        );
        let bytes = fs::read(studio.image_path(&restored.id, &j.id).unwrap()).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes)),
            j.output.as_ref().unwrap().sha256
        );
    }
    let copy = studio.reference(&restored.id, &reference.id).unwrap();
    assert_eq!(copy.parent_job_id.as_deref(), Some(original.id.as_str()));
    assert_eq!(copy.sha256, reference.sha256);
    assert_eq!(studio.rights(&restored.id, &child.id).unwrap(), rights);
    assert_eq!(studio.style_history(&pid).unwrap().len(), 1);
    assert_eq!(studio.style_history(&restored.id).unwrap().len(), 2);
}

#[test]
fn backup_rejects_active_jobs_missing_originals_and_damaged_copies() {
    let root = tempdir().unwrap();
    let (studio, pid) = create(&root.path().join("projects"));
    let j = approved(&studio, &pid, None);
    studio
        .enqueue_batch(&pid, request("simulation", None))
        .unwrap();
    let active = studio.claim_next(&pid, false).unwrap().unwrap();
    assert!(studio.backup_project(&pid).is_err());
    studio.simulated(&pid, &active.id).unwrap();
    let backup = studio.backup_project(&pid).unwrap();
    let copy = root
        .path()
        .join("backups")
        .join(&backup.id)
        .join(format!("originals/{}.png", j.id));
    fs::write(&copy, b"tampered").unwrap();
    assert!(studio.restore_project(&backup.id).is_err());
    fs::remove_file(copy).unwrap();
    assert!(studio.restore_project(&backup.id).is_err());
    fs::remove_file(studio.image_path(&pid, &j.id).unwrap()).unwrap();
    assert!(studio.backup_project(&pid).is_err());
    assert_eq!(studio.backups().unwrap().len(), 1);
    assert_eq!(studio.projects().unwrap().len(), 1);
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    use std::os::windows::{fs::MetadataExt, process::CommandExt};
    // PowerShell's native junction creation requires no Developer Mode or administrative rights.
    let output=Command::new("powershell.exe")
        .creation_flags(0x08000000)
        .args(["-NoProfile","-NonInteractive","-Command",
            "New-Item -ItemType Junction -Path $env:GAMEART_TEST_LINK -Target $env:GAMEART_TEST_TARGET -ErrorAction Stop | Out-Null"])
        .env("GAMEART_TEST_LINK",link).env("GAMEART_TEST_TARGET",target)
        .output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_ne!(
        fs::symlink_metadata(link).unwrap().file_attributes() & 0x400,
        0
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires Windows junction creation privileges within the test temp directory"]
fn windows_junctions_cannot_redirect_project_or_backup_io() {
    let root = tempdir().unwrap();
    let base = root.path().join("작업 폴더");
    let (studio, pid) = create(&base);
    let j = approved(&studio, &pid, None);
    let backup = studio.backup_project(&pid).unwrap();
    let outside = root.path().join("외부 폴더");
    fs::create_dir(&outside).unwrap();
    let name = format!("{}.png", j.id);
    fs::copy(studio.image_path(&pid, &j.id).unwrap(), outside.join(&name)).unwrap();
    let original = base.join(&pid).join("originals");
    fs::rename(&original, base.join(&pid).join("saved")).unwrap();
    junction(&original, &outside);
    let rejected = studio.image_path(&pid, &j.id).is_err() && studio.backup_project(&pid).is_err();
    fs::remove_dir(&original).unwrap();
    assert!(rejected);
    let copied = root
        .path()
        .join("backups")
        .join(&backup.id)
        .join("originals");
    fs::rename(&copied, copied.with_file_name("saved")).unwrap();
    junction(&copied, &outside);
    let rejected_restore = studio.restore_project(&backup.id).is_err();
    fs::remove_dir(&copied).unwrap();
    assert!(rejected_restore);
    assert!(outside.join(&name).is_file());
    assert_eq!(studio.projects().unwrap().len(), 1);
}

#[test]
fn backup_rejects_valid_but_incorrect_parent_links_and_mismatched_promoted_bytes() {
    let root = tempdir().unwrap();
    let (studio, pid) = create(&root.path().join("projects"));
    let a = approved(&studio, &pid, None);
    let b = approved(&studio, &pid, None);
    let reference = studio.derive_reference(&pid, &a.id).unwrap();
    let child = approved(&studio, &pid, Some(reference.id.clone()));
    let project = studio.project_dir(&pid).unwrap();
    let conn = rusqlite::Connection::open(project.join("project.sqlite")).unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    conn.execute(
        "UPDATE lineage SET parent_job_id=?1 WHERE batch_id=?2",
        [&b.id, &child.batch_id],
    )
    .unwrap();
    assert!(
        !conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert!(studio.backup_project(&pid).is_err());
    conn.execute(
        "UPDATE lineage SET parent_job_id=?1 WHERE batch_id=?2",
        [&a.id, &child.batch_id],
    )
    .unwrap();
    studio.backup_project(&pid).unwrap();
    // File and reference metadata agree, but its approved parent's hash is different.
    let bytes = fs::read(studio.image_path(&pid, &b.id).unwrap()).unwrap();
    fs::write(project.join(format!("refs/{}.png", reference.id)), &bytes).unwrap();
    conn.execute(
        "UPDATE reference_images SET sha256=?1 WHERE id=?2",
        [format!("{:x}", Sha256::digest(&bytes)), reference.id],
    )
    .unwrap();
    assert!(studio.backup_project(&pid).is_err());
    assert_eq!(studio.backups().unwrap().len(), 1);
}

#[test]
fn restoring_a_pre_revocation_backup_requires_new_approval_and_archives_historical_delivery() {
    let root = tempdir().unwrap();
    let (studio, pid) = create(&root.path().join("projects"));
    let item = approved(&studio, &pid, None);
    for source in studio.rights(&pid, &item.id).unwrap().sources {
        studio
            .record_rights(
                &pid,
                &item.id,
                RightsInput {
                    key: source.key,
                    status: "approved".into(),
                    scope: "delivery".into(),
                    actor: "검수자".into(),
                    evidence: "테스트용 승인".into(),
                    origin: "원본".into(),
                    expires_at: None,
                    attribution: "".into(),
                },
            )
            .unwrap();
    }
    let original = studio.rights(&pid, &item.id).unwrap();
    assert!(original.blockers.is_empty());
    let mask = "a".repeat(64);
    let current_mask = studio
        .record_mask_rights(
            &pid,
            RightsInput {
                key: format!("mask:{mask}"),
                ..original.sources[0].history[0].input.clone()
            },
        )
        .unwrap();
    assert!(current_mask.blockers.is_empty());
    let source = studio.project_dir(&pid).unwrap().join("exports/old");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("delivery.zip"), b"old").unwrap();
    let backup = studio.backup_project(&pid).unwrap();
    studio
        .record_rights(
            &pid,
            &item.id,
            RightsInput {
                status: "revoked".into(),
                ..original.sources[0].history[0].input.clone()
            },
        )
        .unwrap();
    let restored = studio.restore_project(&backup.id).unwrap();
    let rights = studio.rights(&restored.id, &item.id).unwrap();
    let restored_mask = studio.mask_rights(&restored.id, &mask).unwrap();
    assert_eq!(
        restored_mask.sources[0].history[0].input.status,
        "restricted"
    );
    assert_eq!(
        &restored_mask.sources[0].history[1..],
        &current_mask.sources[0].history
    );
    assert!(!restored_mask.blockers.is_empty());
    assert_eq!(rights.blockers.len(), original.sources.len());
    for (before, after) in original.sources.iter().zip(&rights.sources) {
        assert_eq!(&after.history[1..], &before.history);
        assert_eq!(after.history[0].input.status, "restricted");
        assert!(after.history[0].input.evidence.contains(&backup.id));
    }
    let dest = studio.project_dir(&restored.id).unwrap();
    assert_eq!(fs::read_dir(dest.join("exports")).unwrap().count(), 0);
    assert_eq!(
        fs::read(dest.join(format!(
            "evidence/archived-exports-{}/old/delivery.zip",
            restored.id
        )))
        .unwrap(),
        b"old"
    );
    assert_eq!(fs::read(source.join("delivery.zip")).unwrap(), b"old");
    let second = studio.backup_project(&restored.id).unwrap();
    let copy = studio.restore_project(&second.id).unwrap();
    assert_eq!(studio.rights(&copy.id, &item.id).unwrap(), rights);
    for s in original.sources {
        studio
            .record_rights(&restored.id, &item.id, s.history[0].input.clone())
            .unwrap();
    }
    assert!(
        studio
            .rights(&restored.id, &item.id)
            .unwrap()
            .blockers
            .is_empty()
    );
    assert_eq!(
        studio.rights(&pid, &item.id).unwrap().sources[0].history[0]
            .input
            .status,
        "revoked"
    );
}

#[test]
fn restoring_jobs_never_replays_or_reconnects_work_owned_by_the_original_project() {
    let root = tempdir().unwrap();
    let (studio, pid) = create(&root.path().join("projects"));
    studio.enqueue_batch(&pid, request("real", None)).unwrap();
    let j = studio.claim_next(&pid, true).unwrap().unwrap();
    studio.submitted(&pid, &j.id, "known", 8188).unwrap();
    studio.fail(&pid, &j.id, "SERVER_OFFLINE", true).unwrap();
    studio
        .enqueue_batch(&pid, request("simulation", None))
        .unwrap();
    let backup = studio.backup_project(&pid).unwrap();
    let restored = studio.restore_project(&backup.id).unwrap().id;
    studio.pause_queue(&restored, false).unwrap();
    let jobs = studio.snapshot(&restored).unwrap().jobs;
    assert_eq!(jobs.len(), 2);
    for job in &jobs {
        assert_eq!(job.state, "cancelled");
        assert!(job.error.as_ref().unwrap().contains("RESTORED_QUEUE"));
        assert!(studio.retry_job(&restored, &job.id).is_err());
        assert!(
            studio
                .resolve_job(&restored, &job.id, "retry_check", "tester", "이력 재연결")
                .is_err()
        );
    }
    assert!(studio.recoverable(&restored).unwrap().is_none());
    assert!(studio.claim_next(&restored, true).unwrap().is_none());
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(studio.recoverable(&pid).unwrap().unwrap().0.id, j.id);
    assert_eq!(studio.snapshot(&pid).unwrap().jobs[1].state, "queued");
}
