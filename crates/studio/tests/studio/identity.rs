use super::*;

const WALK: &str = "Full body, dynamic walking pose, mid-stride.";
const RUN: &str = "Full body, running pose with natural balance.";
const FACE: PortraitCrop = PortraitCrop {
    x: 368,
    y: 60,
    size: 240,
};
const SHIRT: RearPatch = RearPatch {
    x: 280,
    y: 310,
    w: 440,
    h: 200,
};

fn edit(reference: &Reference, mode: &str) -> Batch {
    Batch {
        reference_id: Some(reference.id.clone()),
        identity: Some(Identity {
            mode: mode.into(),
            face: FACE,
            anchor_id: reference.id.clone(),
            regions: Vec::new(),
        }),
        width: reference.width,
        height: reference.height,
        ..batch("real")
    }
}

#[test]
fn validate_reference_mode_view_and_crop_before_queueing() {
    let (_root, studio, pid) = open();
    let base = import_reference(&studio, &pid);
    let walking = edit(&base, "pose");
    let outfit = edit(&base, "outfit");
    let expression = edit(&base, "expression");
    let legacy = serde_json::to_value(batch("real")).unwrap();
    assert!(legacy.get("identity").is_none());
    let wire = serde_json::to_value(&walking).unwrap();
    assert_eq!(wire["identity"]["anchorId"], base.id);
    assert!(wire["identity"].get("regions").is_none());
    assert!(
        studio
            .enqueue_character_set(&pid, vec![walking.clone()])
            .is_err()
    );
    for invalid in [
        Batch {
            reference_id: None,
            ..walking.clone()
        },
        Batch {
            reference_id: Some(import_reference(&studio, &pid).id),
            ..walking.clone()
        },
        Batch {
            portrait_crop: Some(FACE),
            ..walking.clone()
        },
        Batch {
            face_mask: Some(FaceMask {
                cx: 500,
                cy: 500,
                rx: 200,
                ry: 250,
            }),
            ..walking.clone()
        },
        Batch {
            kind: "background".into(),
            ..walking.clone()
        },
        Batch {
            views: vec![CHARACTER_VIEWS[0].into()],
            ..walking.clone()
        },
        Batch {
            views: vec![CHARACTER_VIEWS[2].into()],
            mirror_rear: true,
            ..walking.clone()
        },
        Batch {
            views: vec![CHARACTER_VIEWS[4].into()],
            ..walking.clone()
        },
        Batch {
            views: vec![RUN.into()],
            ..outfit.clone()
        },
        Batch {
            views: vec![RUN.into()],
            ..expression.clone()
        },
        Batch {
            portrait_crop: Some(FACE),
            views: vec![CHARACTER_VIEWS[3].into()],
            ..expression.clone()
        },
        Batch {
            height: 1024,
            ..walking.clone()
        },
        edit(&base, "custom"),
    ] {
        assert!(studio.preview(&pid, &invalid).is_err());
        assert!(studio.enqueue_batch(&pid, invalid).is_err());
    }
    for crop in [
        PortraitCrop { x: 800, ..FACE },
        PortraitCrop { y: 600, ..FACE },
        PortraitCrop { size: 63, ..FACE },
    ] {
        let mut invalid = outfit.clone();
        invalid.identity.as_mut().unwrap().face = crop;
        assert!(studio.preview(&pid, &invalid).is_err());
    }
    for (mut invalid, regions) in [
        (walking.clone(), vec![SHIRT]),
        (expression, vec![SHIRT]),
        (outfit.clone(), vec![SHIRT; 7]),
        (outfit.clone(), vec![RearPatch { x: 900, ..SHIRT }]),
    ] {
        invalid.identity.as_mut().unwrap().regions = regions;
        assert!(studio.enqueue_batch(&pid, invalid).is_err());
    }
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
    let sim = Batch {
        mode: "simulation".into(),
        views: vec!["".into(), WALK.into(), RUN.into()],
        ..walking
    };
    studio.enqueue_batch(&pid, sim).unwrap();
    for _ in 0..3 {
        let j = claim(&studio, &pid);
        assert!(j.quality.is_none());
        assert!(j.prompt.contains("Change only the body pose"));
        assert!(j.prompt.contains(&j.view));
        studio.simulated(&pid, &j.id).unwrap();
    }
}

#[test]
fn approved_clothing_supersedes_old_wardrobe_for_all_later_poses() {
    let (_root, studio, pid) = open();
    let first = finish(
        &studio,
        &pid,
        Batch {
            locks: [
                ("face".into(), "green eyes".into()),
                ("hair".into(), "red curls".into()),
                ("weapon".into(), "sheathed sword".into()),
                ("outfit".into(), "old coat".into()),
                ("ornaments".into(), "silver buttons".into()),
                ("colors".into(), "moss green".into()),
            ]
            .into(),
            ..batch("real")
        },
    );
    let base = promote(&studio, &pid, &first.id);
    let mut outfit = edit(&base, "outfit");
    outfit.identity.as_mut().unwrap().regions = vec![SHIRT];
    outfit.prompt = "A blue jacket.".into();
    outfit.locks = first.locks.clone();
    let mut conflict = outfit.clone();
    conflict.locks.insert("hair".into(), "black bob".into());
    assert!(studio.enqueue_batch(&pid, conflict).is_err());
    let changed = finish(&studio, &pid, outfit.clone());
    assert_eq!(preview_batch(&outfit).unwrap()[0].prompt, changed.prompt);
    assert_eq!(changed.locks.len(), 3);
    assert_eq!(changed.identity, outfit.identity);
    for text in [
        "Image 2",
        "Change only the clothes",
        "green eyes",
        "red curls",
        "sheathed sword",
        "A blue jacket.",
    ] {
        assert!(changed.prompt.contains(text));
    }
    for text in ["old coat", "silver buttons", "moss green"] {
        assert!(!changed.prompt.contains(text));
    }
    assert_eq!(changed.parent_job_id.as_ref(), Some(&first.id));
    assert!(studio.derive_reference(&pid, &changed.id).is_err());
    let again = promote(&studio, &pid, &changed.id);
    assert_ne!(again.id, base.id);
    assert_eq!(again.sha256, changed.output.as_ref().unwrap().sha256);
    assert_eq!(again.parent_job_id.as_ref(), Some(&changed.id));
    assert_eq!(
        studio.derive_reference(&pid, &changed.id).unwrap().id,
        again.id
    );
    assert!(
        studio
            .derive_expression_reference(&pid, &changed.id)
            .is_err()
    );
    assert_eq!(studio.references(&pid).unwrap().len(), 2);
    assert!(studio.identity_origin(&pid, &base.id).unwrap().is_none());
    let (origin, face) = studio.identity_origin(&pid, &again.id).unwrap().unwrap();
    assert_eq!(origin.id, base.id);
    assert_eq!(face, FACE);
    let mut pose = edit(&again, "pose");
    pose.parent_job_id = Some(first.id);
    assert!(studio.preview(&pid, &pose).is_err());
    pose.parent_job_id = None;
    pose.views = vec![RUN.into()];
    let running = finish(&studio, &pid, pose);
    assert_eq!(running.parent_job_id.as_ref(), Some(&changed.id));
    assert_eq!(running.locks, changed.locks);
    assert!(!running.prompt.contains("old coat"));
    assert!(running.prompt.contains(RUN));
    assert_eq!(promote(&studio, &pid, &running.id).id, again.id);
    let smile = finish(
        &studio,
        &pid,
        Batch {
            views: vec![CHARACTER_VIEWS[3].into()],
            ..edit(&again, "expression")
        },
    );
    assert_eq!(smile.locks, changed.locks);
    assert!(smile.prompt.contains("green eyes"));
    assert!(smile.prompt.contains("smile"));
    for unwanted in [
        "sheathed sword",
        "old coat",
        "Image 2",
        "shoulders",
        "same expression",
    ] {
        assert!(!smile.prompt.contains(unwanted));
    }
    assert_eq!(promote(&studio, &pid, &smile.id).id, again.id);
    assert_eq!(studio.references(&pid).unwrap().len(), 2);
}

#[test]
fn expression_on_pose_keeps_exact_frame_and_routes_new_edits_to_latest_outfit_after_restore() {
    let (_root, studio, pid) = open();
    let base = import_reference(&studio, &pid);
    let outfit = finish(
        &studio,
        &pid,
        Batch {
            width: 768,
            height: 576,
            ..edit(&base, "outfit")
        },
    );
    let current = promote(&studio, &pid, &outfit.id);
    let updated = finish(&studio, &pid, edit(&current, "outfit"));
    let coat = promote(&studio, &pid, &updated.id);
    let running = finish(
        &studio,
        &pid,
        Batch {
            views: vec![RUN.into()],
            ..edit(&coat, "pose")
        },
    );
    assert!(
        studio
            .derive_expression_reference(&pid, &running.id)
            .is_err()
    );
    assert_eq!(promote(&studio, &pid, &running.id).id, coat.id);
    let exact = studio
        .derive_expression_reference(&pid, &running.id)
        .unwrap();
    assert_eq!(exact.parent_job_id.as_ref(), Some(&running.id));
    assert_eq!(exact.sha256, running.output.unwrap().sha256);
    assert_eq!(
        studio
            .derive_expression_reference(&pid, &running.id)
            .unwrap()
            .id,
        exact.id
    );
    for mode in ["pose", "outfit"] {
        let invalid = edit(&exact, mode);
        assert!(studio.preview(&pid, &invalid).is_err());
        assert!(studio.enqueue_batch(&pid, invalid).is_err());
    }
    let mut faces = edit(&exact, "expression");
    faces.views = CHARACTER_VIEWS[3..]
        .iter()
        .copied()
        .map(str::to_owned)
        .collect();
    faces.identity.as_mut().unwrap().face = PortraitCrop {
        x: 303,
        y: 97,
        size: 152,
    };
    let preview = studio.preview(&pid, &faces).unwrap();
    assert_eq!(preview.len(), 3);
    studio.enqueue_batch(&pid, faces.clone()).unwrap();
    let mut jobs = Vec::new();
    for (expected, word) in preview.iter().zip(["smile", "surprise", "frown"]) {
        let face = finish_next(&studio, &pid);
        assert_eq!(face.prompt, expected.prompt);
        assert!(face.prompt.contains(word));
        assert_eq!((face.width, face.height), (768, 576));
        assert_eq!(face.parent_job_id.as_ref(), Some(&running.id));
        assert_eq!(face.reference_id.as_ref(), Some(&exact.id));
        assert_eq!(face.identity, faces.identity);
        assert!(face.portrait_crop.is_none() && face.face_mask.is_none());
        assert_eq!(promote(&studio, &pid, &face.id).id, coat.id);
        assert!(studio.derive_expression_reference(&pid, &face.id).is_err());
        jobs.push(face);
    }
    assert!(studio.trash_asset(&pid, &running.id).is_err());
    assert!(studio.trash_asset(&pid, &updated.id).is_err());
    let backup = studio.backup_project(&pid).unwrap();
    let restored = studio.restore_project(&backup.id).unwrap().id;
    let (original, first_face) = studio
        .identity_origin(&restored, &exact.id)
        .unwrap()
        .unwrap();
    assert_eq!(original.id, base.id);
    assert_eq!(first_face, FACE);
    let (original, first_face) = studio
        .identity_origin(&restored, &coat.id)
        .unwrap()
        .unwrap();
    assert_eq!(original.id, base.id);
    assert_eq!(first_face, FACE);
    for face in jobs {
        assert_eq!(
            studio.derive_reference(&restored, &face.id).unwrap().id,
            coat.id
        );
        assert_eq!(
            studio.job(&restored, &face.id).unwrap().identity,
            faces.identity
        );
    }
    assert_eq!(studio.references(&restored).unwrap().len(), 4);
    let custom = studio
        .preview(
            &restored,
            &Batch {
                prompt: "Wink with the left eye.".into(),
                ..edit(&exact, "expression")
            },
        )
        .unwrap();
    assert!(custom[0].prompt.contains("Wink with the left eye."));
}

#[test]
fn expression_style_uses_second_slot_and_original_rights_apply_to_descendants() {
    let (_root, studio, pid) = open();
    let original = import_reference(&studio, &pid);
    let swatch = import_reference(&studio, &pid);
    let mut settings = input();
    settings.style.style_reference_id = Some(swatch.id.clone());
    let version = studio.save_project(&pid, settings).unwrap().version;
    let changed = finish(&studio, &pid, edit(&original, "outfit"));
    let outfit = promote(&studio, &pid, &changed.id);
    for (mode, position) in [("pose", 3), ("expression", 2)] {
        let plan = Batch {
            project_style: true,
            version,
            ..edit(&outfit, mode)
        };
        let job = finish(&studio, &pid, plan);
        assert_eq!(job.reference_id.as_ref(), Some(&outfit.id));
        assert_eq!(job.style_reference_id.as_ref(), Some(&swatch.id));
        assert!(
            job.prompt
                .starts_with(&format!("Use Image {position} only"))
        );
        assert_eq!(promote(&studio, &pid, &job.id).id, outfit.id);
    }
    let (ancestor, face) = studio.identity_origin(&pid, &outfit.id).unwrap().unwrap();
    assert_eq!(ancestor.id, original.id);
    assert_eq!(face, FACE);
    let key = format!("reference:{}", original.id);
    studio
        .record_rights(
            &pid,
            &changed.id,
            RightsInput {
                status: "revoked".into(),
                ..approval(&key)
            },
        )
        .unwrap();
    assert!(studio.identity_origin(&pid, &outfit.id).is_err());
    assert!(studio.derive_reference(&pid, &changed.id).is_err());
    assert!(studio.preview(&pid, &edit(&outfit, "pose")).is_err());
    assert!(studio.preview(&pid, &edit(&outfit, "expression")).is_err());
}

#[test]
fn revision_preserves_anchor_and_restores_original_clothing_for_pose_edits() {
    let (_root, studio, pid) = open();
    let parent = finish(
        &studio,
        &pid,
        Batch {
            locks: [
                ("outfit".into(), "original coat".into()),
                ("hair".into(), "short hair".into()),
            ]
            .into(),
            ..batch("real")
        },
    );
    let anchor = promote(&studio, &pid, &parent.id);
    let changed = finish(&studio, &pid, edit(&anchor, "outfit"));
    studio
        .review_asset(
            &pid,
            &changed.id,
            ReviewInput {
                status: "revision".into(),
                notes: "Keep both feet visible.".into(),
                ..approved()
            },
        )
        .unwrap();
    let mut revision = Batch {
        revision_of: Some(changed.id),
        views: vec![WALK.into()],
        project_style: true,
        ..edit(&anchor, "pose")
    };
    revision.reference_id = None;
    let proposal = studio.preview(&pid, &revision).unwrap();
    let corrected = finish(&studio, &pid, revision);
    assert_eq!(corrected.prompt, proposal[0].prompt);
    assert_eq!(corrected.locks, parent.locks);
    assert_eq!(corrected.reference_id, Some(anchor.id));
    assert!(corrected.prompt.contains("Keep both feet visible."));
    assert!(corrected.prompt.contains("original coat"));
    assert!(corrected.prompt.contains("Color palette:"));
}

#[test]
fn compare_once_per_output_without_generating_another_job() {
    let (_root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    let batch = Batch {
        views: vec![WALK.into(), RUN.into(), "".into()],
        ..edit(&source, "pose")
    };
    studio.enqueue_batch(&pid, batch.clone()).unwrap();
    let first = finish_next(&studio, &pid);
    studio.enqueue_batch(&pid, batch).unwrap();
    assert_eq!(studio.pending_check(&pid).unwrap().unwrap().id, first.id);
    assert!(
        studio
            .record_check(&pid, &first.id, Ok(Some("구도")))
            .is_err()
    );
    assert!(
        studio
            .record_identity_check(&pid, &first.id, None, 101, Some(FACE))
            .is_err()
    );
    assert!(
        studio
            .record_identity_check(
                &pid,
                &first.id,
                None,
                88,
                Some(PortraitCrop { x: 900, ..FACE })
            )
            .is_err()
    );
    studio.pause_queue(&pid, true).unwrap();
    studio
        .record_identity_check(&pid, &first.id, None, 98, Some(FACE))
        .unwrap();
    assert_eq!(
        studio.job(&pid, &first.id).unwrap().quality.as_deref(),
        Some("검사 대기")
    );
    studio.pause_queue(&pid, false).unwrap();
    studio
        .record_identity_check(&pid, &first.id, Some("눈매 확인"), 43, Some(FACE))
        .unwrap();
    studio
        .record_identity_check(&pid, &first.id, None, 98, Some(FACE))
        .unwrap();
    let checked = studio.job(&pid, &first.id).unwrap();
    assert_eq!(checked.identity_score, Some(43));
    assert_eq!(checked.identity_match, Some(FACE));
    assert_eq!(checked.sequence, first.sequence + 1);
    assert_eq!(
        checked.quality.as_deref(),
        Some("수동 검수 필요 · 눈매 확인 · 유사도 지표 43/100")
    );
    let second = finish_next(&studio, &pid);
    studio
        .record_identity_check(&pid, &second.id, None, 0, None)
        .unwrap();
    let missing = studio.job(&pid, &second.id).unwrap();
    assert!(missing.quality.unwrap().starts_with("수동 검수 필요"));
    assert_eq!(missing.identity_score, None);
    let last = finish_next(&studio, &pid);
    studio
        .record_identity_check(&pid, &last.id, None, 86, Some(FACE))
        .unwrap();
    assert_eq!(
        studio.job(&pid, &last.id).unwrap().quality.as_deref(),
        Some("얼굴 비교 통과 · 유사도 지표 86/100")
    );
    assert!(studio.pending_check(&pid).unwrap().is_none());
    assert_eq!(studio.snapshot(&pid).unwrap().jobs.len(), 3);
    assert_eq!(promote(&studio, &pid, &last.id).id, source.id);
}

#[test]
fn original_coordinates_survive_reduction_restart_and_backup() {
    let (root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    let b = Batch {
        low_memory: true,
        seeds: vec!["73".into(), "74".into()],
        ..edit(&source, "outfit")
    };
    studio.enqueue_batch(&pid, b.clone()).unwrap();
    let j = claim(&studio, &pid);
    studio.fail(&pid, &j.id, "GPU_OOM", false).unwrap();
    assert!(studio.reduced_job(&pid, &j.id, 512, 512).is_err());
    let trial = studio.reduced_job(&pid, &j.id, 768, 576).unwrap();
    assert_eq!(trial.identity, b.identity);
    assert_eq!(trial.prompt, j.prompt);
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, trial.id);
    studio.resolve_reduction(&pid, &trial.id, true).unwrap();
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(studio.pending_check(&pid).unwrap().unwrap().id, trial.id);
    let matched = PortraitCrop {
        x: 276,
        y: 45,
        size: 180,
    };
    studio
        .record_identity_check(&pid, &trial.id, None, 94, Some(matched))
        .unwrap();
    let sibling = finish_next(&studio, &pid);
    assert_eq!(sibling.identity, b.identity);
    assert_eq!((sibling.width, sibling.height), (768, 576));
    let backup = studio.backup_project(&pid).unwrap();
    let restored = studio.restore_project(&backup.id).unwrap().id;
    let completed = studio.job(&restored, &trial.id).unwrap();
    assert_eq!(completed.identity, b.identity);
    assert_eq!(completed.identity_match, Some(matched));
    assert_eq!(completed.identity_score, Some(94));
    assert_eq!(completed.reference_id.as_deref(), Some(source.id.as_str()));
    studio.pause_queue(&restored, false).unwrap();
    assert_eq!(
        studio.pending_check(&restored).unwrap().unwrap().id,
        sibling.id
    );
}
