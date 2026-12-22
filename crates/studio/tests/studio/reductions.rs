use super::*;

fn automatic(studio: &Studio, pid: &str) -> Batch {
    Batch {
        width: 832,
        height: 1216,
        views: CHARACTER_VIEWS[..3].iter().map(|s| s.to_string()).collect(),
        reference_id: Some(import_reference(studio, pid).id),
        ..batch("real")
    }
}

#[test]
fn ordinary_trial_failure_pauses_before_any_full_size_sibling_even_after_restart() {
    let (root, studio, pid) = open();
    let request = automatic(&studio, &pid);
    studio.enqueue_character_set(&pid, vec![request]).unwrap();
    let first = claim(&studio, &pid);
    studio.fail(&pid, &first.id, "GPU_OOM", false).unwrap();
    let trial = studio.reduced_job(&pid, &first.id, 624, 912).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(claim(&studio, &pid).id, trial.id);
    studio.submitted(&pid, &trial.id, "failed", 8188).unwrap();
    studio.running(&pid, &trial.id).unwrap();
    studio
        .fail(&pid, &trial.id, "INFERENCE_FAILED", false)
        .unwrap();
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
    drop(studio);

    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let state = studio.snapshot(&pid).unwrap();
    assert!(state.paused && state.reduction_offer.is_none());
    assert_eq!(state.jobs[3].state, "failed");
    assert_eq!(state.jobs[3].error.as_deref(), Some("INFERENCE_FAILED"));
    for peer in &state.jobs[1..=2] {
        assert_eq!(peer.state, "queued");
        assert_eq!(peer.attempt, 0);
        assert_eq!((peer.width, peer.height), (832, 1216));
    }
    studio.retry_job(&pid, &trial.id).unwrap();
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(claim(&studio, &pid).id, trial.id);
}

#[test]
fn rights_revoked_during_trial_review_finish_the_check_without_a_retry() {
    let (root, studio, pid) = open();
    let request = automatic(&studio, &pid);
    studio.enqueue_character_set(&pid, vec![request]).unwrap();
    let first = claim(&studio, &pid);
    studio.fail(&pid, &first.id, "GPU_OOM", false).unwrap();
    let trial = studio.reduced_job(&pid, &first.id, 624, 912).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, trial.id);
    studio
        .record_rights(
            &pid,
            &trial.id,
            RightsInput {
                status: "revoked".into(),
                ..approval("model:flux-2-klein-4b")
            },
        )
        .unwrap();
    studio.resolve_reduction(&pid, &trial.id, false).unwrap();
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(studio.pending_check(&pid).unwrap().unwrap().id, trial.id);
    studio
        .record_check(&pid, &trial.id, Ok(Some("구도")))
        .unwrap();
    drop(studio);

    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    assert!(studio.pending_check(&pid).unwrap().is_none());
    let state = studio.snapshot(&pid).unwrap();
    assert_eq!(state.jobs.len(), 5);
    let verdict = state.jobs[3].quality.as_deref().unwrap();
    assert!(verdict.starts_with("수동 검수 필요") && verdict.contains("권리 제한"));
    assert_eq!(state.jobs[3].state, "succeeded");
    let next = studio.claim_next(&pid, false).unwrap().unwrap();
    assert_eq!(next.mode, "simulation");
}

fn test_png(width: u32, value: u8) -> Vec<u8> {
    let image = image::GrayImage::from_pixel(width, 512, image::Luma([value]));
    let mut buffer = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

#[test]
fn missing_original_recovers_only_an_exact_decodable_png_of_the_recorded_size() {
    let (root, studio, pid) = open();
    let base = root.path().join("게임 아트 작업실");
    let png = test_png(512, 0);
    let wrong_size = test_png(496, 0);
    let invalid = &png[..png.len() / 2];
    let mut files = Vec::new();
    for (data, pending_check) in [
        (png.as_slice(), false),
        (wrong_size.as_slice(), false),
        (invalid, false),
        (png.as_slice(), true),
    ] {
        if pending_check {
            let mut request = automatic(&studio, &pid);
            request.views.truncate(1);
            request.width = 512;
            request.height = 512;
            studio.enqueue_character_set(&pid, vec![request]).unwrap();
        } else {
            let request = Batch {
                width: 512,
                height: 512,
                ..batch("real")
            };
            studio.enqueue_batch(&pid, request).unwrap();
        }
        let j = claim(&studio, &pid);
        studio.submitted(&pid, &j.id, &j.id, 8188).unwrap();
        studio.saving(&pid, &j.id).unwrap();
        let path = studio.image_path(&pid, &j.id).unwrap();
        fs::write(&path, data).unwrap();
        let result = Output {
            sha256: format!("{:x}", Sha256::digest(data)),
            width: j.width,
            height: j.height,
            ..output()
        };
        studio.succeed(&pid, &j.id, result).unwrap();
        if !pending_check {
            studio.review_asset(&pid, &j.id, approved()).unwrap();
        }
        fs::remove_file(&path).unwrap();
        files.push(path);
    }
    drop(studio);
    let studio = Studio::open(&base).unwrap();
    let missing = studio.snapshot(&pid).unwrap().jobs;
    assert!(
        missing.iter().all(|j| j.state == "needs_review"
            && j.error.as_deref().unwrap().starts_with("OUTPUT_MISSING"))
    );
    drop(studio);

    // A different valid PNG has the right size but the wrong digest. The other two
    // have the recorded digest but cannot validate as a 512 × 512 PNG.
    fs::write(&files[0], test_png(512, 1)).unwrap();
    fs::write(&files[1], &wrong_size).unwrap();
    fs::write(&files[2], invalid).unwrap();
    fs::create_dir(&files[3]).unwrap();
    let studio = Studio::open(&base).unwrap();
    for (prior, j) in missing.iter().zip(studio.snapshot(&pid).unwrap().jobs) {
        assert_eq!(j.sequence, prior.sequence);
        assert_eq!(j.state, "needs_review");
    }
    assert!(studio.recoverable(&pid).unwrap().is_none());
    drop(studio);

    fs::write(&files[0], &png).unwrap();
    fs::remove_dir(&files[3]).unwrap();
    fs::write(&files[3], &png).unwrap();
    let studio = Studio::open(&base).unwrap();
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    let restored = &jobs[0];
    assert_eq!(restored.state, "succeeded");
    assert_eq!(restored.sequence, missing[0].sequence + 1);
    assert_eq!(restored.attempt, 1);
    assert_eq!(restored.latest_review_status.as_deref(), Some("approved"));
    assert!(restored.error.is_none());
    assert!(jobs[1..3].iter().all(|j| j.state == "needs_review"));
    assert_eq!(jobs[3].state, "succeeded");
    let verdict = jobs[3].quality.as_deref().unwrap();
    assert!(verdict.starts_with("수동 검수 필요"));
    assert!(studio.pending_check(&pid).unwrap().is_none());
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
    assert_eq!(fs::read(&files[0]).unwrap(), png);
}

#[test]
fn prior_recipes_remain_standard_and_cannot_change_profile_under_the_same_id() {
    let (_root, studio, pid) = open();
    let mut legacy = batch("real");
    let wire = serde_json::to_value(&legacy).unwrap();
    assert!(wire.get("lowMemory").is_none());
    let submitted: Batch = serde_json::from_value(wire).unwrap();
    assert!(!submitted.low_memory);
    studio.enqueue_batch(&pid, submitted).unwrap();
    studio.enqueue_batch(&pid, legacy.clone()).unwrap();
    legacy.low_memory = true;
    assert_eq!(serde_json::to_value(&legacy).unwrap()["lowMemory"], true);
    assert!(studio.enqueue_batch(&pid, legacy).is_err());
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 1);
    assert!(!jobs[0].low_memory);
}

#[test]
fn only_the_requested_edit_profile_can_run_a_waiting_job() {
    for low in [false, true] {
        let (_root, studio, pid) = open();
        let mut request = automatic(&studio, &pid);
        request.low_memory = low;
        studio.enqueue_batch(&pid, request).unwrap();
        studio.enqueue_batch(&pid, batch("simulation")).unwrap();
        let sim = studio
            .claim_with_profiles(&pid, true, low, !low)
            .unwrap()
            .unwrap();
        assert_eq!(sim.mode, "simulation");
        studio.simulated(&pid, &sim.id).unwrap();
        assert!(
            studio
                .claim_with_profiles(&pid, true, low, !low)
                .unwrap()
                .is_none()
        );
        let next = studio
            .claim_with_profiles(&pid, false, !low, low)
            .unwrap()
            .unwrap();
        assert_eq!(next.low_memory, low);
    }
}

#[test]
fn low_memory_survives_restart_reduction_automatic_retry_and_restore() {
    let (root, studio, pid) = open();
    let low = Batch {
        low_memory: true,
        width: 624,
        height: 912,
        ..automatic(&studio, &pid)
    };
    let standard = Batch {
        batch_id: Uuid::new_v4().to_string(),
        low_memory: false,
        ..low.clone()
    };
    studio
        .enqueue_character_set(&pid, vec![low, standard])
        .unwrap();
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let first = claim(&studio, &pid);
    assert!(first.low_memory);
    studio.fail(&pid, &first.id, "RAM_OOM", false).unwrap();
    assert!(studio.snapshot(&pid).unwrap().paused);
    let trial = studio.reduced_job(&pid, &first.id, 512, 752).unwrap();
    assert!(trial.low_memory);
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, trial.id);
    let offer = studio.snapshot(&pid).unwrap().reduction_offer.unwrap();
    assert_eq!(offer.count, 2);
    studio.resolve_reduction(&pid, &trial.id, true).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    studio
        .record_check(&pid, &trial.id, Ok(Some("구도")))
        .unwrap();
    let state = studio.snapshot(&pid).unwrap();
    let retry = state.jobs.last().unwrap();
    assert_eq!(retry.retry_of.as_ref(), Some(&trial.id));
    assert!(retry.low_memory);
    assert_eq!((retry.width, retry.height), (512, 752));
    assert!(
        state.jobs[1..3]
            .iter()
            .all(|j| j.low_memory && j.width == 512)
    );
    assert!(
        state.jobs[3..6]
            .iter()
            .all(|j| !j.low_memory && j.width == 624)
    );
    let backup = studio.backup_project(&pid).unwrap();
    let restored = studio.restore_project(&backup.id).unwrap();
    let copy = studio.snapshot(&restored.id).unwrap();
    assert!(copy.paused);
    assert_eq!(copy.jobs.len(), state.jobs.len());
    for (saved, restored) in state.jobs.iter().zip(copy.jobs) {
        assert_eq!(saved.id, restored.id);
        assert_eq!(saved.low_memory, restored.low_memory);
    }
}

#[test]
fn trial_runs_first_and_only_an_explicit_choice_resizes_matching_queued_siblings() {
    let (root, studio, pid) = open();
    let full = automatic(&studio, &pid);
    let faces = Batch {
        width: 1024,
        height: 1024,
        batch_id: Uuid::new_v4().to_string(),
        views: CHARACTER_VIEWS[3..].iter().map(|s| s.to_string()).collect(),
        ..full.clone()
    };
    studio
        .enqueue_character_set(&pid, vec![full.clone(), faces])
        .unwrap();
    let separate = Batch {
        batch_id: Uuid::new_v4().to_string(),
        ..full
    };
    studio.enqueue_character_set(&pid, vec![separate]).unwrap();
    let before = studio.snapshot(&pid).unwrap().jobs;
    let first = claim(&studio, &pid);
    studio.fail(&pid, &first.id, "GPU_OOM", false).unwrap();
    let trial = studio.reduced_job(&pid, &first.id, 624, 912).unwrap();
    assert_eq!(trial.quality.as_deref(), Some("검사 대기"));
    assert_eq!(trial.reference_id, first.reference_id);
    assert_eq!(trial.seed, first.seed);
    assert_eq!(trial.prompt, first.prompt);
    assert!(studio.reduced_job(&pid, &first.id, 624, 912).is_err());
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, trial.id);
    drop(studio);

    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let snapshot = studio.snapshot(&pid).unwrap();
    assert!(snapshot.paused);
    let offer = snapshot.reduction_offer.unwrap();
    assert_eq!(offer.job_id, trial.id);
    assert_eq!((offer.width, offer.height, offer.count), (624, 912, 2));
    assert!(studio.reduced_job(&pid, &first.id, 624, 912).is_err());
    assert!(studio.retry_job(&pid, &first.id).is_err());
    assert_eq!(snapshot.jobs[1].width, 832);
    assert!(studio.pause_queue(&pid, false).is_err());
    assert!(studio.resolve_reduction(&pid, &first.id, true).is_err());
    studio.resolve_reduction(&pid, &trial.id, true).unwrap();
    assert!(studio.resolve_reduction(&pid, &trial.id, true).is_err());
    let after = studio.snapshot(&pid).unwrap();
    assert!(after.paused && after.reduction_offer.is_none());
    for (index, (before, after)) in before.iter().zip(&after.jobs).enumerate() {
        let expected = if (1..=2).contains(&index) {
            (624, 912)
        } else {
            (before.width, before.height)
        };
        assert_eq!((after.width, after.height), expected);
        assert_eq!(after.id, before.id);
        assert_eq!(after.seed, before.seed);
        assert_eq!(after.prompt, before.prompt);
    }
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(studio.pending_check(&pid).unwrap().unwrap().id, trial.id);
    studio.record_check(&pid, &trial.id, Ok(None)).unwrap();
    let side = finish_next(&studio, &pid);
    assert_eq!((side.width, side.height), (624, 912));
    assert_eq!(
        studio.checked_siblings(&pid, &side.id).unwrap()[0].id,
        trial.id
    );
    studio
        .record_check(&pid, &side.id, Ok(Some("구도")))
        .unwrap();
    let retry = studio.snapshot(&pid).unwrap().jobs.pop().unwrap();
    assert_eq!(retry.retry_of.as_ref(), Some(&side.id));
    assert_eq!((retry.width, retry.height), (624, 912));
}

#[test]
fn reduced_retry_cannot_reset_the_one_retry_limit_after_another_oom() {
    let (_root, studio, pid) = open();
    let mut full = automatic(&studio, &pid);
    full.views.truncate(1);
    studio.enqueue_character_set(&pid, vec![full]).unwrap();
    let first = finish_next(&studio, &pid);
    studio
        .record_check(&pid, &first.id, Ok(Some("구도")))
        .unwrap();
    let retry = claim(&studio, &pid);
    studio.fail(&pid, &retry.id, "GPU_OOM", false).unwrap();
    let smaller = studio.reduced_job(&pid, &retry.id, 624, 912).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(claim(&studio, &pid).id, smaller.id);
    studio.fail(&pid, &smaller.id, "GPU_OOM", false).unwrap();
    let last = studio.reduced_job(&pid, &smaller.id, 512, 768).unwrap();
    assert!(studio.retry_job(&pid, &retry.id).is_err());
    assert!(studio.reduced_job(&pid, &retry.id, 624, 912).is_err());
    assert!(studio.snapshot(&pid).unwrap().paused);
    assert!(studio.claim_next(&pid, true).unwrap().is_none());
    studio.pause_queue(&pid, false).unwrap();
    let result = finish_next(&studio, &pid);
    assert_eq!(result.id, last.id);
    assert_eq!(result.retry_of, Some(first.id));
    assert_eq!(result.seed, retry.seed);
    assert_eq!(result.reduced_from, Some(smaller.id));
    studio
        .record_check(&pid, &result.id, Ok(Some("구도")))
        .unwrap();
    let after = studio.snapshot(&pid).unwrap();
    assert!(!after.paused && after.reduction_offer.is_none());
    assert_eq!(after.jobs.len(), 4);
    assert_eq!(
        after.jobs[3].quality.as_deref(),
        Some("수동 검수 필요 · 구도")
    );
}

#[test]
fn split_angles_in_one_automatic_set_preserve_rear_protection_and_skip_cancelled_peers() {
    let (_root, studio, pid) = open();
    let full = automatic(&studio, &pid);
    let patches = vec![RearPatch {
        x: 700,
        y: 100,
        w: 150,
        h: 650,
    }];
    let batches = full
        .views
        .iter()
        .enumerate()
        .map(|(index, view)| Batch {
            batch_id: Uuid::new_v4().to_string(),
            width: 1024,
            height: 768,
            views: vec![view.clone()],
            rear_patches: if index == 2 { patches.clone() } else { vec![] },
            mirror_rear: index == 2,
            ..full.clone()
        })
        .collect();
    studio.enqueue_character_set(&pid, batches).unwrap();
    let first = claim(&studio, &pid);
    studio.fail(&pid, &first.id, "GPU_OOM", false).unwrap();
    let trial = studio.reduced_job(&pid, &first.id, 768, 576).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, trial.id);
    let snapshot = studio.snapshot(&pid).unwrap();
    assert_eq!(snapshot.reduction_offer.unwrap().count, 2);
    studio.cancel_job(&pid, &snapshot.jobs[1].id).unwrap();
    studio.resolve_reduction(&pid, &trial.id, true).unwrap();
    assert_eq!(studio.job(&pid, &snapshot.jobs[1].id).unwrap().width, 1024);
    studio.pause_queue(&pid, false).unwrap();
    let rear = claim(&studio, &pid);
    assert_eq!((rear.width, rear.height), (768, 576));
    assert_eq!(rear.rear_patches, patches);
    assert!(rear.mirror_rear);
}

#[test]
fn simulations_do_not_skip_an_unfinished_remote_reconciliation() {
    let (_root, studio, pid) = open();
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    let real = claim(&studio, &pid);
    studio.submitted(&pid, &real.id, "original", 8188).unwrap();
    studio.fail(&pid, &real.id, "SERVER_OFFLINE", true).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert!(studio.claim_next(&pid, false).unwrap().is_none());
    assert!(studio.retry_job(&pid, &real.id).is_err());
    assert_eq!(studio.recoverable(&pid).unwrap().unwrap().1, "original");
}

#[test]
fn simulation_can_pass_an_unavailable_edit_trial_but_other_real_jobs_cannot() {
    let (_root, studio, pid) = open();
    let request = automatic(&studio, &pid);
    studio.enqueue_character_set(&pid, vec![request]).unwrap();
    let first = claim(&studio, &pid);
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    studio.fail(&pid, &first.id, "GPU_OOM", false).unwrap();
    let trial = studio.reduced_job(&pid, &first.id, 624, 912).unwrap();
    assert!(studio.claim_available(&pid, true, false).unwrap().is_none());
    studio.pause_queue(&pid, false).unwrap();
    let sim = studio.claim_available(&pid, true, false).unwrap().unwrap();
    assert_eq!(sim.mode, "simulation");
    studio.simulated(&pid, &sim.id).unwrap();
    assert!(studio.claim_available(&pid, true, false).unwrap().is_none());
    let ready = studio.claim_available(&pid, false, true).unwrap().unwrap();
    assert_eq!(ready.id, trial.id);
}

#[test]
fn editing_support_alone_never_submits_a_text_job() {
    let (_root, studio, pid) = open();
    studio.enqueue_batch(&pid, batch("real")).unwrap();
    studio.enqueue_batch(&pid, batch("simulation")).unwrap();
    let sim = studio.claim_available(&pid, false, true).unwrap().unwrap();
    assert_eq!(sim.mode, "simulation");
    studio.simulated(&pid, &sim.id).unwrap();
    assert!(studio.claim_available(&pid, false, true).unwrap().is_none());
    let text = studio.claim_available(&pid, true, false).unwrap().unwrap();
    assert_eq!(text.mode, "real");
}

#[test]
fn legacy_queued_trial_is_migrated_on_open_but_not_replayed_from_a_backup() {
    let (root, studio, pid) = open();
    let batch = automatic(&studio, &pid);
    studio.enqueue_character_set(&pid, vec![batch]).unwrap();
    let original = claim(&studio, &pid);
    studio.fail(&pid, &original.id, "GPU_OOM", false).unwrap();
    let trial = studio.reduced_job(&pid, &original.id, 624, 912).unwrap();
    // Reproduce v7: reductions were linked to the failed original, but had no
    // separate character check row and the planner didn't record set IDs.
    let path = studio.project_dir(&pid).unwrap().join("project.sqlite");
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        "DELETE FROM character_checks WHERE job_id IN (SELECT job_id FROM reductions);
         DROP TABLE reduction_sizes;
         DROP TABLE reduction_trials;
         DROP TABLE character_sets;
         PRAGMA user_version=7;",
    )
    .unwrap();
    drop(conn);
    let backup = studio.backup_project(&pid).unwrap();
    let copy = studio.restore_project(&backup.id).unwrap().id;
    assert!(studio.snapshot(&copy).unwrap().paused);
    studio.pause_queue(&copy, false).unwrap();
    assert_eq!(studio.job(&copy, &trial.id).unwrap().state, "cancelled");
    assert!(studio.claim_next(&copy, true).unwrap().is_none());
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    assert!(studio.snapshot(&pid).unwrap().paused);
    studio.pause_queue(&pid, false).unwrap();
    let result = finish_next(&studio, &pid);
    assert_eq!(result.id, trial.id);
    assert_eq!(result.quality.as_deref(), Some("검사 대기"));
    let offer = studio.snapshot(&pid).unwrap().reduction_offer.unwrap();
    assert_eq!(offer.count, 2);
}

#[test]
fn restoring_successful_trial_cannot_trigger_a_second_automatic_retry() {
    let (_root, studio, pid) = open();
    let batch = automatic(&studio, &pid);
    studio.enqueue_character_set(&pid, vec![batch]).unwrap();
    let original = claim(&studio, &pid);
    studio.fail(&pid, &original.id, "GPU_OOM", false).unwrap();
    let trial = studio.reduced_job(&pid, &original.id, 624, 912).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, trial.id);
    let backup = studio.backup_project(&pid).unwrap();
    let copy = studio.restore_project(&backup.id).unwrap().id;
    let state = studio.snapshot(&copy).unwrap();
    assert!(state.paused && state.reduction_offer.is_none());
    assert!(studio.resolve_reduction(&copy, &trial.id, true).is_err());
    studio.pause_queue(&copy, false).unwrap();
    assert!(studio.pending_check(&copy).unwrap().is_none());
    assert!(studio.claim_next(&copy, true).unwrap().is_none());
    assert!(
        studio
            .job(&copy, &trial.id)
            .unwrap()
            .quality
            .unwrap()
            .contains("수동 검수 필요")
    );
    let source = studio.snapshot(&pid).unwrap();
    assert_eq!(source.reduction_offer.unwrap().job_id, trial.id);
    assert_eq!(
        studio.job(&pid, &trial.id).unwrap().quality.as_deref(),
        Some("검사 대기")
    );
}

#[test]
fn simultaneous_approvals_cannot_create_two_trials_or_apply_conflicting_choices() {
    let (_root, studio, pid) = open();
    let batch = automatic(&studio, &pid);
    studio.enqueue_character_set(&pid, vec![batch]).unwrap();
    let first = claim(&studio, &pid);
    studio.fail(&pid, &first.id, "GPU_OOM", false).unwrap();
    let gate = Barrier::new(2);
    let trial = thread::scope(|scope| {
        let register = || {
            gate.wait();
            studio.reduced_job(&pid, &first.id, 624, 912)
        };
        let other = scope.spawn(register);
        let results = [register(), other.join().unwrap()];
        let mut created = results.into_iter().filter_map(Result::ok);
        let trial = created.next().unwrap();
        assert!(created.next().is_none());
        trial
    });
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, trial.id);
    let applied = thread::scope(|scope| {
        let choose = |apply| {
            gate.wait();
            studio.resolve_reduction(&pid, &trial.id, apply)
        };
        let other = scope.spawn(move || choose(false));
        let applied = choose(true).is_ok();
        assert_ne!(applied, other.join().unwrap().is_ok());
        applied
    });
    let after = studio.snapshot(&pid).unwrap();
    assert!(after.paused && after.reduction_offer.is_none());
    for peer in &after.jobs[1..=2] {
        assert_eq!(peer.width, if applied { 624 } else { 832 });
    }
}
