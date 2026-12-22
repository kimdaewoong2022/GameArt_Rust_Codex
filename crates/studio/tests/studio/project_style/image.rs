use super::*;

fn with_image(rid: &str) -> ProjectInput {
    let mut settings = art();
    settings.style.style_reference_id = Some(rid.into());
    settings
}

#[test]
fn style_sample_is_the_exact_approved_pose_or_expression_while_content_uses_the_anchor() {
    let (_root, studio, pid) = open();
    let source = import_reference(&studio, &pid);
    for mode in ["pose", "expression"] {
        let j = finish(
            &studio,
            &pid,
            Batch {
                reference_id: Some(source.id.clone()),
                identity: Some(Identity {
                    anchor_id: source.id.clone(),
                    mode: mode.into(),
                    face: PortraitCrop {
                        x: 300,
                        y: 50,
                        size: 200,
                    },
                    regions: vec![],
                }),
                width: source.width,
                height: source.height,
                ..batch("real")
            },
        );
        assert!(studio.derive_style_reference(&pid, &j.id).is_err());
        assert_eq!(promote(&studio, &pid, &j.id).id, source.id);
        let sample = studio.derive_style_reference(&pid, &j.id).unwrap();
        assert_eq!(sample.parent_job_id.as_ref(), Some(&j.id));
        assert_eq!(sample.sha256, j.output.unwrap().sha256);
        assert_eq!(
            studio.derive_style_reference(&pid, &j.id).unwrap().id,
            sample.id
        );
        assert_eq!(studio.derive_reference(&pid, &j.id).unwrap().id, source.id);
        studio.trash_asset(&pid, &j.id).unwrap();
        assert!(studio.derive_style_reference(&pid, &j.id).is_err());
        assert!(studio.save_project(&pid, with_image(&sample.id)).is_err());
    }
}

#[test]
fn image_is_scoped_to_the_project_and_checked_before_the_revision_is_committed() {
    let (_root, studio, pid) = open();
    let rid = import_reference(&studio, &pid).id;
    let other = studio.create_project(input()).unwrap().id;
    assert!(studio.create_project(with_image(&rid)).is_err());
    assert!(studio.save_project(&other, with_image(&rid)).is_err());
    assert!(studio.save_project(&pid, with_image("../escape")).is_err());
    assert_eq!(studio.style_history(&other).unwrap().len(), 1);
    let path = studio.reference_path(&pid, &rid).unwrap();
    fs::write(&path, b"different image").unwrap();
    assert!(studio.save_project(&pid, with_image(&rid)).is_err());
    assert_eq!(studio.style_history(&pid).unwrap().len(), 1);
    fs::write(&path, STUB_PNG).unwrap();
    let project = studio.save_project(&pid, with_image(&rid)).unwrap();
    assert_eq!(project.version, 2);
    assert_eq!(
        serde_json::to_value(project.style).unwrap()["styleReferenceId"],
        rid
    );
    fs::remove_file(&path).unwrap();
    assert!(studio.preview(&pid, &styled("real")).is_err());
    assert!(studio.enqueue_batch(&pid, styled("real")).is_err());
    assert!(studio.save_project(&pid, with_image(&rid)).is_err());
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
}

#[test]
fn image_alone_uses_the_selected_edit_profile_and_keeps_the_p0_prompt_after_the_direction() {
    let (_root, studio, pid) = open();
    let rid = import_reference(&studio, &pid).id;
    studio.save_project(&pid, with_image(&rid)).unwrap();
    for (kind, low_memory) in [("character", false), ("background", true)] {
        let b = Batch {
            kind: kind.into(),
            low_memory,
            ..styled("real")
        };
        let prompt = studio.preview(&pid, &b).unwrap().remove(0).prompt;
        assert!(prompt.starts_with("Create a new illustration in the art style of Image 1."));
        assert!(prompt.ends_with(&format!("\nA keeper.\n{BLOCK}")));
        let pasted = Batch {
            prompt: prompt.clone(),
            ..b.clone()
        };
        assert_eq!(studio.preview(&pid, &pasted).unwrap()[0].prompt, prompt);
        studio.enqueue_batch(&pid, b.clone()).unwrap();
        assert!(
            studio
                .claim_with_profiles(&pid, true, low_memory, !low_memory)
                .unwrap()
                .is_none()
        );
        let job = studio
            .claim_with_profiles(&pid, false, !low_memory, low_memory)
            .unwrap()
            .unwrap();
        assert_eq!(job.style_reference_id.as_ref(), Some(&rid));
        assert_eq!(job.reference_id, None);
        assert_eq!(job.parent_job_id, None);
        assert_eq!(job.prompt, prompt);
        assert_eq!(job.base_prompt, b.prompt);
        studio.fail(&pid, &job.id, "failed", false).unwrap();
    }
    // Neither a pre-P0 request nor an opt-in batch for a text-only version
    // may pick up the active style image.
    for request in [
        Batch {
            version: 2,
            ..batch("real")
        },
        Batch {
            project_style: true,
            ..batch("real")
        },
    ] {
        studio.enqueue_batch(&pid, request).unwrap();
        let j = studio.claim_available(&pid, true, false).unwrap().unwrap();
        assert!(j.style_reference_id.is_none());
        assert!(!j.prompt.contains("Image 1"));
        studio.fail(&pid, &j.id, "failed", false).unwrap();
    }
}

#[test]
fn image_survives_style_change_reopen_retry_reduction_and_restore() {
    let (root, studio, pid) = open();
    let rid = import_reference(&studio, &pid).id;
    studio.save_project(&pid, with_image(&rid)).unwrap();
    studio.enqueue_batch(&pid, styled("real")).unwrap();
    let j = claim(&studio, &pid);
    studio.fail(&pid, &j.id, "failed", false).unwrap();
    studio.save_project(&pid, art()).unwrap();
    drop(studio);
    let studio = Studio::open(&root.path().join("게임 아트 작업실")).unwrap();
    studio.retry_job(&pid, &j.id).unwrap();
    let retry = claim(&studio, &pid);
    assert_eq!(retry.style_reference_id.as_ref(), Some(&rid));
    assert_eq!(retry.prompt, j.prompt);
    studio.fail(&pid, &retry.id, "GPU_OOM", false).unwrap();
    let reduced = studio.reduced_job(&pid, &retry.id, 768, 768).unwrap();
    assert_eq!(reduced.style_reference_id.as_ref(), Some(&rid));
    assert_eq!(reduced.prompt, j.prompt);
    studio.cancel_job(&pid, &reduced.id).unwrap();
    let backup = studio.backup_project(&pid).unwrap();
    let restored = studio.restore_project(&backup.id).unwrap();
    assert!(restored.style.style_reference_id.is_none());
    assert_eq!(
        studio
            .job(&restored.id, &j.id)
            .unwrap()
            .style_reference_id
            .as_ref(),
        Some(&rid)
    );
    assert_eq!(
        studio.preview(&restored.id, &styled("real")).unwrap()[0].prompt,
        j.prompt
    );
    assert_eq!(
        fs::read(studio.reference_path(&restored.id, &rid).unwrap()).unwrap(),
        STUB_PNG
    );
}

#[test]
fn style_uses_last_image_even_when_content_and_style_reuse_one_file() {
    let (_root, studio, pid) = open();
    let r = import_reference(&studio, &pid);
    studio.save_project(&pid, with_image(&r.id)).unwrap();
    for (mode, number) in [
        (None, 2),
        (Some("pose"), 3),
        (Some("outfit"), 3),
        (Some("expression"), 2),
    ] {
        let request = Batch {
            reference_id: Some(r.id.clone()),
            identity: mode.map(|m| Identity {
                anchor_id: r.id.clone(),
                mode: m.into(),
                face: PortraitCrop {
                    x: 300,
                    y: 50,
                    size: 200,
                },
                regions: vec![],
            }),
            width: r.width,
            height: r.height,
            ..styled("real")
        };
        let p = studio.preview(&pid, &request).unwrap().remove(0).prompt;
        assert!(p.starts_with(&format!("Use Image {number} only for brushwork")));
        assert_eq!(p.matches("only for brushwork").count(), 1);
        let j = finish(&studio, &pid, request);
        assert_eq!(j.reference_id, j.style_reference_id);
        assert_eq!(j.prompt, p);
        assert_eq!(j.reference_ids().count(), 1);
        assert_eq!(studio.rights(&pid, &j.id).unwrap().sources.len(), 5);
    }
}

#[test]
fn style_source_crosses_kinds_without_importing_locks_and_rights_follow_both_branches() {
    let (_root, studio, pid) = open();
    let external = import_reference(&studio, &pid);
    let first = finish(
        &studio,
        &pid,
        Batch {
            reference_id: Some(external.id.clone()),
            locks: [("face".into(), "freckles".into())].into(),
            ..batch("real")
        },
    );
    let value = promote(&studio, &pid, &first.id);
    studio.save_project(&pid, with_image(&value.id)).unwrap();
    assert!(studio.trash_asset(&pid, &first.id).is_err());
    let bg = finish(
        &studio,
        &pid,
        Batch {
            kind: "background".into(),
            ..styled("real")
        },
    );
    assert!(bg.parent_job_id.is_none() && bg.locks.is_empty());
    assert!(!bg.prompt.contains("freckles"));
    let content = promote(&studio, &pid, &bg.id);
    let child = finish(
        &studio,
        &pid,
        Batch {
            kind: "background".into(),
            reference_id: Some(content.id),
            ..styled("real")
        },
    );
    // The original is reached by both paths. It must be reviewed exactly once.
    assert_eq!(child.parent_job_id.as_deref(), Some(bg.id.as_str()));
    let report = studio.rights(&pid, &child.id).unwrap();
    assert_eq!(report.sources.len(), 7);
    let restored = studio
        .restore_project(&studio.backup_project(&pid).unwrap().id)
        .unwrap();
    assert_eq!(restored.style.style_reference_id, Some(value.id));
    assert_eq!(studio.rights(&restored.id, &child.id).unwrap(), report);
    studio.enqueue_batch(&pid, styled("real")).unwrap();
    let pending = claim(&studio, &pid);
    let revoke = RightsInput {
        status: "revoked".into(),
        ..approval(&format!("reference:{}", external.id))
    };
    studio.record_rights(&pid, &child.id, revoke).unwrap();
    assert!(
        studio
            .record_prompt(&pid, &pending.id, "test", 8188)
            .is_err()
    );
    studio.fail(&pid, &pending.id, "failed", false).unwrap();
    assert!(studio.retry_job(&pid, &pending.id).is_err());
    assert!(studio.preview(&pid, &styled("real")).is_err());
    assert!(studio.enqueue_batch(&pid, styled("real")).is_err());
}

#[test]
fn backup_rejects_dangling_style_reference_and_cycles() {
    let (_root, studio, pid) = open();
    let rid = import_reference(&studio, &pid).id;
    studio.save_project(&pid, with_image(&rid)).unwrap();
    let j = finish(&studio, &pid, styled("real"));
    let cycle = promote(&studio, &pid, &j.id);
    let conn = rusqlite::Connection::open(studio.project_dir(&pid).unwrap().join("project.sqlite"))
        .unwrap();
    for invalid in [Uuid::new_v4().to_string(), cycle.id] {
        conn.execute(
            "UPDATE style_revisions SET input_json=?1 WHERE version=2",
            [serde_json::to_string(&with_image(&invalid)).unwrap()],
        )
        .unwrap();
        assert!(studio.backup_project(&pid).is_err());
        assert!(studio.rights(&pid, &j.id).is_err());
    }
}

#[test]
fn image_only_style_reserves_model_directions_and_counts_toward_prompt_limit() {
    let (_root, studio, pid) = open();
    let mut settings = with_image(&import_reference(&studio, &pid).id);
    settings.style.technique.clear();
    settings.style.palette.clear();
    settings.style.lighting.clear();
    for text in [
        "Render as pixel art.",
        "Art style: abstract.",
        "Lighting: noon.",
        "Color palette: magenta.",
    ] {
        assert!(settings.style.check_prompt(text).is_err());
    }
    for text in ["No pixel art.", "A watercolor shop.", "A midnight harbor."] {
        settings.style.check_prompt(text).unwrap();
    }
    studio.save_project(&pid, settings).unwrap();
    let long = Batch {
        prompt: "x".repeat(3890),
        ..styled("real")
    };
    assert!(studio.preview(&pid, &long).is_err());
    assert!(studio.enqueue_batch(&pid, long).is_err());
}
