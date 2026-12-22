use super::*;

const FRONT: &str = "Full-body front view, facing the viewer.";
const LEFT: &str = "Full-body profile showing the character's own left side.";
const REAR: &str = "Full-body rear view, facing away from the viewer.";
const SMILE: &str = "Head and shoulders portrait with a gentle smile.";

#[test]
fn camera_keeps_the_weapon_separate_from_a_far_hip_pouch_and_front_clasp() {
    let b = Batch {
        reference_id: Some(Uuid::new_v4().to_string()),
        views: [FRONT, LEFT, REAR, SMILE, "Bowing"]
            .map(String::from)
            .to_vec(),
        mirror_rear: true,
        locks: [
            ("equipment".into(), "leather pouch on right hip".into()),
            ("weapon".into(), "long silver axe".into()),
            ("weaponSide".into(), "left hand".into()),
            (
                "ornaments".into(),
                "silver rivets, square front clasp".into(),
            ),
        ]
        .into(),
        portrait_crop: Some(PortraitCrop {
            x: 0,
            y: 0,
            size: 256,
        }),
        ..batch("real")
    };
    let preview = preview_batch(&b).unwrap();
    assert!(preview[0].prompt.contains("left hand on the RIGHT"));
    assert!(preview[0].prompt.contains("LEFT edge of the waist"));
    assert!(
        preview[1]
            .prompt
            .contains("left hand on the visible near side")
    );
    assert!(!preview[1].prompt.contains("leather pouch"));
    assert!(preview[2].prompt.contains("left hand on the LEFT"));
    assert!(preview[2].prompt.contains("RIGHT edge of the waist"));
    assert!(preview[2].prompt.contains("silver rivets"));
    assert!(!preview[2].prompt.contains("square front clasp"));
    assert!(!preview[3].prompt.contains("silver axe"));
    assert!(!preview[3].prompt.contains("leather pouch"));
    assert!(preview[4].prompt.contains("square front clasp"));
    assert!(preview[4].prompt.ends_with("Bowing"));
}

#[test]
fn right_hand_hip_and_back_mounts_have_different_camera_instructions() {
    let mut b = Batch {
        reference_id: Some(Uuid::new_v4().to_string()),
        views: [FRONT, LEFT, REAR].map(String::from).to_vec(),
        ..batch("real")
    };
    for (mount, front, side, rear) in [
        (
            "오른손",
            "right hand on the LEFT",
            "far side",
            "right hand on the RIGHT",
        ),
        (
            "left hip",
            "left hip on the RIGHT",
            "visible left hip",
            "left hip on the LEFT",
        ),
        (
            "right hip",
            "right hip on the LEFT",
            "far side",
            "right hip on the RIGHT",
        ),
        (
            "back",
            "behind the torso",
            "behind the shoulder",
            "across the back",
        ),
    ] {
        b.locks.insert("weaponSide".into(), mount.into());
        for (combo, expected) in preview_batch(&b).unwrap().iter().zip([front, side, rear]) {
            assert!(combo.prompt.contains(expected), "{mount} {expected}");
        }
    }
}

#[test]
fn hip_mount_is_subject_relative_and_free_edits_are_untouched() {
    let mut b = Batch {
        reference_id: Some(Uuid::new_v4().to_string()),
        views: [FRONT, LEFT, REAR, "Custom pose."]
            .map(String::from)
            .to_vec(),
        mirror_rear: true,
        ..batch("real")
    };
    for (hip, front, back, profile) in [
        ("left hip", "RIGHT", "LEFT", "near side"),
        ("오른쪽 허리", "LEFT", "RIGHT", "far side"),
    ] {
        b.locks.insert("orientation".into(), hip.into());
        let preview = preview_batch(&b).unwrap();
        assert!(preview[0].prompt.contains(front));
        assert!(preview[1].prompt.contains(profile));
        assert!(preview[2].prompt.contains(back));
        assert!(preview[3].prompt.ends_with("Custom pose."));
    }
    b.locks
        .insert("orientation".into(), "left hip and right hip".into());
    assert!(
        !preview_batch(&b).unwrap()[0]
            .prompt
            .contains("edge of the waist")
    );
    b.mirror_rear = false;
    b.reference_id = None;
    b.locks.clear();
    assert_eq!(
        preview_batch(&b).unwrap()[0].prompt,
        format!("A keeper. {FRONT}")
    );
}

#[test]
fn invalid_crops_and_mirror_flags_are_rejected_before_enqueue() {
    let (_root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    let mut b = Batch {
        reference_id: Some(source.id),
        views: vec![SMILE.into()],
        ..batch("real")
    };
    for (x, y, size) in [
        (0, 0, 63),
        (source.width - 62, 0, 64),
        (0, source.height - 62, 64),
        (u32::MAX, 0, 64),
        (0, 0, u32::MAX),
    ] {
        b.portrait_crop = Some(PortraitCrop { x, y, size });
        assert!(studio.preview(&pid, &b).is_err());
        assert!(studio.enqueue_batch(&pid, b.clone()).is_err());
    }
    b.portrait_crop = Some(PortraitCrop {
        x: 0,
        y: 0,
        size: 128,
    });
    assert!(studio.preview(&pid, &b).is_ok());
    b.mirror_rear = true;
    assert!(studio.preview(&pid, &b).is_err());
    b.views = vec![REAR.into()];
    assert!(studio.preview(&pid, &b).is_err());
    b.portrait_crop = None;
    b.kind = "background".into();
    assert!(studio.preview(&pid, &b).is_err());
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
}

#[test]
fn waist_gear_stays_in_history_outside_the_face_frame() {
    let (_root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    let mut b = Batch {
        reference_id: Some(source.id),
        views: vec![SMILE.into(), REAR.into()],
        mirror_rear: true,
        portrait_crop: Some(PortraitCrop {
            x: 0,
            y: 0,
            size: 128,
        }),
        ..batch("real")
    };
    b.locks
        .insert("equipment".into(), "lamp at left hip".into());
    b.locks.insert("headwear".into(), "yellow hood".into());
    studio.enqueue_batch(&pid, b.clone()).unwrap();
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert!(jobs[0].prompt.contains("yellow hood"));
    assert!(!jobs[0].prompt.contains("lamp"));
    assert!(jobs[1].prompt.contains("lamp at left hip"));
    assert!(jobs[1].prompt.contains("yellow hood"));
    assert_eq!(jobs[0].locks, b.locks);
    assert_eq!(jobs[1].locks, b.locks);
    assert!(!jobs[0].mirror_rear && jobs[1].mirror_rear);
    assert_eq!(jobs[0].portrait_crop, b.portrait_crop);
    assert!(jobs[1].portrait_crop.is_none());
}

#[test]
fn face_mask_requires_a_bounded_ellipse_on_a_square_cropped_portrait() {
    let (_root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    let mask = FaceMask {
        cx: 500,
        cy: 30,
        rx: 500,
        ry: 30,
    };
    let valid = Batch {
        reference_id: Some(source.id),
        views: vec![SMILE.into()],
        portrait_crop: Some(PortraitCrop {
            x: 0,
            y: 0,
            size: 128,
        }),
        face_mask: Some(mask),
        ..batch("real")
    };
    assert!(studio.preview(&pid, &valid).is_ok());
    for invalid in [
        FaceMask { cx: 501, ..mask },
        FaceMask { cy: 29, ..mask },
        FaceMask { ry: 29, ..mask },
        FaceMask { rx: 501, ..mask },
        FaceMask {
            cx: u32::MAX,
            ..mask
        },
        FaceMask {
            ry: u32::MAX,
            ..mask
        },
    ] {
        let b = Batch {
            face_mask: Some(invalid),
            ..valid.clone()
        };
        assert!(studio.preview(&pid, &b).is_err());
        assert!(studio.enqueue_batch(&pid, b).is_err());
    }
    for invalid in [
        Batch {
            portrait_crop: None,
            ..valid.clone()
        },
        Batch {
            reference_id: None,
            ..valid.clone()
        },
        Batch {
            height: 768,
            ..valid.clone()
        },
        Batch {
            kind: "background".into(),
            ..valid.clone()
        },
        Batch {
            views: vec![FRONT.into()],
            ..valid
        },
    ] {
        assert!(studio.preview(&pid, &invalid).is_err());
        assert!(studio.enqueue_batch(&pid, invalid).is_err());
    }
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
}

#[test]
fn weapon_position_and_ornaments_are_inherited_and_cannot_be_replaced() {
    let (_root, studio, pid) = open();
    let b = Batch {
        locks: [
            ("weapon".into(), "single silver scimitar".into()),
            ("weaponSide".into(), "왼손".into()),
            ("ornaments".into(), "three brass clasps".into()),
        ]
        .into(),
        ..batch("real")
    };
    let original = finish(&studio, &pid, b);
    let source = promote(&studio, &pid, &original.id);
    let mut plan = Batch {
        reference_id: Some(source.id),
        views: vec![FRONT.into(), LEFT.into(), REAR.into()],
        ..batch("real")
    };
    for key in original.locks.keys() {
        plan.locks.insert(key.clone(), "changed".into());
        assert!(studio.preview(&pid, &plan).is_err());
        assert!(studio.enqueue_batch(&pid, plan.clone()).is_err());
        plan.locks.clear();
    }
    studio.enqueue_batch(&pid, plan).unwrap();
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 4);
    for job in &jobs[1..] {
        assert_eq!(job.locks, original.locks);
        assert_eq!(job.parent_job_id.as_deref(), Some(original.id.as_str()));
    }
}

#[test]
fn rear_patches_require_a_mirrored_character_and_matching_reference_aspect() {
    assert!(rear_aspect_fits(100, 100, 103, 100));
    assert!(!rear_aspect_fits(100, 100, 96, 100));
    assert!(!rear_aspect_fits(0, 100, 100, 0));
    assert!(rear_aspect_fits(u32::MAX, u32::MAX, u32::MAX, u32::MAX));
    let (_root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    let patch = RearPatch {
        x: 990,
        y: 0,
        w: 10,
        h: 1000,
    };
    let mut b = Batch {
        reference_id: Some(source.id),
        height: 768,
        views: vec![REAR.into()],
        mirror_rear: true,
        rear_patches: vec![patch; 6],
        ..batch("real")
    };
    assert!(studio.preview(&pid, &b).is_ok());
    assert_eq!(
        serde_json::to_value(&b).unwrap()["rearPatches"][0]["x"],
        990
    );
    for invalid in [
        RearPatch { x: 991, ..patch },
        RearPatch { y: 1, ..patch },
        RearPatch { w: 9, ..patch },
        RearPatch { h: 9, ..patch },
        RearPatch {
            x: u32::MAX,
            ..patch
        },
        RearPatch {
            w: u32::MAX,
            ..patch
        },
    ] {
        b.rear_patches[0] = invalid;
        assert!(studio.preview(&pid, &b).is_err());
        assert!(studio.enqueue_batch(&pid, b.clone()).is_err());
    }
    b.rear_patches = vec![patch; 7];
    assert!(studio.preview(&pid, &b).is_err());
    b.rear_patches = vec![patch];
    let reject = |invalid: Batch| {
        assert!(studio.preview(&pid, &invalid).is_err());
        assert!(studio.enqueue_batch(&pid, invalid).is_err());
    };
    reject(Batch {
        mirror_rear: false,
        ..b.clone()
    });
    reject(Batch {
        reference_id: None,
        ..b.clone()
    });
    reject(Batch {
        height: 1024,
        ..b.clone()
    });
    reject(Batch {
        kind: "background".into(),
        ..b.clone()
    });
    reject(Batch {
        views: vec![LEFT.into()],
        ..b
    });
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
}

#[test]
fn rear_patches_persist_only_for_rear_jobs_across_reopen_retry_and_reduction() {
    let (root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    let patch = RearPatch {
        x: 700,
        y: 100,
        w: 150,
        h: 650,
    };
    let patches = vec![patch, RearPatch { x: 80, ..patch }];
    let b = Batch {
        reference_id: Some(source.id),
        height: 768,
        views: vec![FRONT.into(), REAR.into()],
        mirror_rear: true,
        rear_patches: patches.clone(),
        ..batch("real")
    };
    studio.enqueue_batch(&pid, b).unwrap();
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    let front = claim(&studio, &pid);
    assert!(front.rear_patches.is_empty());
    studio.fail(&pid, &front.id, "GPU_OOM", false).unwrap();
    let smaller = studio.reduced_job(&pid, &front.id, 768, 576).unwrap();
    assert!(!smaller.mirror_rear && smaller.rear_patches.is_empty());
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(finish_next(&studio, &pid).id, smaller.id);
    studio.resolve_reduction(&pid, &smaller.id, false).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    let rear = claim(&studio, &pid);
    assert_eq!((rear.width, rear.height), (1024, 768));
    assert_eq!(rear.rear_patches, patches);
    studio.fail(&pid, &rear.id, "GPU_OOM", false).unwrap();
    assert!(studio.reduced_job(&pid, &rear.id, 768, 768).is_err());
    let smaller = studio.reduced_job(&pid, &rear.id, 768, 576).unwrap();
    assert_eq!(smaller.rear_patches, patches);
    assert!(studio.retry_job(&pid, &rear.id).is_err());
    studio.cancel_job(&pid, &smaller.id).unwrap();
    studio.retry_job(&pid, &rear.id).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    assert_eq!(claim(&studio, &pid).rear_patches, patches);
}

#[test]
fn checked_siblings_follow_retries_and_ignore_trash_and_other_batches() {
    let (_root, studio, pid) = open();
    let reference_id = Some(import_reference(&studio, &pid).id);
    let make = || Batch {
        reference_id: reference_id.clone(),
        views: vec![FRONT.into(), REAR.into()],
        ..batch("real")
    };
    studio.enqueue_character_set(&pid, vec![make()]).unwrap();
    let first = finish_next(&studio, &pid);
    studio
        .record_check(&pid, &first.id, Ok(Some("검사")))
        .unwrap();
    let second = finish_next(&studio, &pid);
    assert!(
        studio
            .checked_siblings(&pid, &second.id)
            .unwrap()
            .is_empty()
    );
    studio.record_check(&pid, &second.id, Ok(None)).unwrap();
    let retry = finish_next(&studio, &pid);
    assert_eq!(
        studio.checked_siblings(&pid, &retry.id).unwrap()[0].id,
        second.id
    );
    studio.record_check(&pid, &retry.id, Ok(None)).unwrap();
    assert_eq!(
        studio.checked_siblings(&pid, &second.id).unwrap()[0].id,
        retry.id
    );
    studio.trash_asset(&pid, &retry.id).unwrap();
    assert!(
        studio
            .checked_siblings(&pid, &second.id)
            .unwrap()
            .is_empty()
    );
    studio.enqueue_character_set(&pid, vec![make()]).unwrap();
    let separate = finish_next(&studio, &pid);
    assert!(
        studio
            .checked_siblings(&pid, &separate.id)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn automatic_checks_are_atomic_and_retry_only_once() {
    let (_root, studio, pid) = open();
    let b = Batch {
        reference_id: Some(import_reference(&studio, &pid).id),
        views: vec![FRONT.into()],
        ..batch("real")
    };
    assert!(
        studio
            .enqueue_character_set(&pid, vec![b.clone(), batch("simulation")])
            .is_err()
    );
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
    studio.enqueue_character_set(&pid, vec![b]).unwrap();
    let j = finish_next(&studio, &pid);
    studio.pause_queue(&pid, true).unwrap();
    assert!(studio.pending_check(&pid).unwrap().is_none());
    studio.record_check(&pid, &j.id, Ok(None)).unwrap();
    studio.pause_queue(&pid, false).unwrap();
    studio.trash_asset(&pid, &j.id).unwrap();
    assert!(studio.pending_check(&pid).unwrap().is_none());
    studio.restore_asset(&pid, &j.id).unwrap();
    assert_eq!(studio.pending_check(&pid).unwrap().unwrap().id, j.id);
    for _ in 0..2 {
        studio.record_check(&pid, &j.id, Ok(Some("구도"))).unwrap();
    }
    let next = finish_next(&studio, &pid);
    assert_eq!(next.seed, "0");
    assert_eq!(next.retry_of.as_ref(), Some(&j.id));
    assert_eq!(next.view, j.view);
    studio
        .record_check(&pid, &next.id, Ok(Some("구도")))
        .unwrap();
    assert!(studio.pending_check(&pid).unwrap().is_none());
    let jobs = studio.snapshot(&pid).unwrap().jobs;
    assert_eq!(jobs.len(), 2);
    assert!(
        jobs.iter()
            .any(|j| j.quality.as_deref() == Some("수동 검수 필요 · 구도"))
    );
}
