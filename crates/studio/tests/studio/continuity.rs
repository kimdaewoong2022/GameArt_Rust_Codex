use super::*;

const FRONT: &str = "Full-body front view, facing the viewer.";
const LEFT: &str = "Full-body profile showing the character's own left side.";
const REAR: &str = "Full-body rear view, facing away from the viewer.";
const SMILE: &str = "Head and shoulders portrait with a gentle smile.";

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
