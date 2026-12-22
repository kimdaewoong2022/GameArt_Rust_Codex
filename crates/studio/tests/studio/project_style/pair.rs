use super::*;

fn landscape(studio: &Studio, pid: &str) -> Reference {
    let png = [STUB_PNG, b" landscape"].concat();
    let hash = format!("{:x}", Sha256::digest(&png));
    studio
        .register_reference(pid, "harbor.png", 1280, 720, &hash, true, &png)
        .unwrap()
}

fn pair(first: &str, second: &str, strength: u8) -> ProjectInput {
    let mut settings = art();
    settings.style.style_reference_id = Some(first.into());
    settings.style.secondary_style_reference_id = Some(second.into());
    settings.style.palette_strength = strength;
    settings
}

#[test]
fn styles_require_two_distinct_permitted_images_in_the_same_project() {
    let (_root, studio, pid) = open();
    let other = studio.create_project(input()).unwrap().id;
    let a = import_reference(&studio, &pid);
    let b = landscape(&studio, &pid);
    let mut missing = pair(&a.id, &b.id, 0);
    missing.style.style_reference_id = None;
    assert!(studio.save_project(&pid, missing.clone()).is_err());
    missing.style.secondary_style_reference_id = None;
    missing.style.palette_strength = 20;
    assert!(studio.save_project(&pid, missing).is_err());
    for invalid in [
        pair(&a.id, &a.id, 50),
        pair(&a.id, &import_reference(&studio, &pid).id, 50),
        pair(&a.id, &landscape(&studio, &other).id, 50),
        pair(&a.id, "../bad", 50),
        pair(&a.id, &b.id, 101),
    ] {
        assert!(studio.save_project(&pid, invalid).is_err());
    }
    let path = studio.reference_path(&pid, &b.id).unwrap();
    fs::write(&path, STUB_PNG).unwrap();
    assert!(studio.save_project(&pid, pair(&a.id, &b.id, 80)).is_err());
    assert_eq!(studio.style_history(&pid).unwrap().len(), 1);
}

#[test]
fn pair_and_strength_are_pinned_to_opted_in_revision_and_survive_oom_and_restore() {
    let (_root, studio, pid) = open();
    let a = import_reference(&studio, &pid);
    let b = landscape(&studio, &pid);
    let v2 = studio.save_project(&pid, pair(&a.id, &b.id, 75)).unwrap();
    assert_eq!(
        v2.style.style_reference_ids().collect::<Vec<_>>(),
        [&a.id, &b.id]
    );
    let style_json = serde_json::to_value(&v2.style).unwrap();
    assert_eq!(style_json["secondaryStyleReferenceId"], b.id);
    assert_eq!(style_json["paletteStrength"], 75);
    studio.save_project(&pid, pair(&a.id, &b.id, 0)).unwrap();
    let q = styled("real");
    let prompt = studio.preview(&pid, &q).unwrap().remove(0).prompt;
    assert!(prompt.starts_with(
        "Create a new illustration. Use Image 1 (character) and Image 2 (environment)"
    ));
    assert!(prompt.ends_with(&format!("\nA keeper.\n{BLOCK}")));
    for version in [2, 3] {
        let mut pasted = styled("real");
        pasted.version = version;
        pasted.prompt = prompt.clone();
        assert_eq!(studio.preview(&pid, &pasted).unwrap()[0].prompt, prompt);
    }
    studio.enqueue_batch(&pid, q).unwrap();
    assert!(studio.claim_available(&pid, true, false).unwrap().is_none());
    let j = claim(&studio, &pid);
    assert_eq!(j.palette_strength, 75);
    assert_eq!(j.reference_ids().collect::<Vec<_>>(), [&a.id, &b.id]);
    studio.fail(&pid, &j.id, "test failure", false).unwrap();
    studio.retry_job(&pid, &j.id).unwrap();
    let retry = claim(&studio, &pid);
    assert_eq!(retry.palette_strength, 75);
    assert_eq!(retry.prompt, prompt);
    studio.fail(&pid, &retry.id, "GPU_OOM", false).unwrap();
    let reduced = studio.reduced_job(&pid, &retry.id, 768, 768).unwrap();
    assert_eq!(reduced.palette_strength, 75);
    assert_eq!(reduced.secondary_style_reference_id.as_ref(), Some(&b.id));
    studio.cancel_job(&pid, &reduced.id).unwrap();
    let restored = studio
        .restore_project(&studio.backup_project(&pid).unwrap().id)
        .unwrap();
    assert_eq!(restored.style.palette_strength, 0);
    assert_eq!(
        restored.style.secondary_style_reference_id.as_ref(),
        Some(&b.id)
    );
    let old = studio.job(&restored.id, &j.id).unwrap();
    assert_eq!(old.palette_strength, 75);
    assert_eq!(old.prompt, prompt);
    assert_eq!(old.reference_ids().collect::<Vec<_>>(), [&a.id, &b.id]);
}

#[test]
fn single_reference_correction_is_opt_in_and_old_jobs_keep_their_wire_format() {
    let (_root, studio, pid) = open();
    let r = import_reference(&studio, &pid);
    let mut input = art();
    input.style.style_reference_id = Some(r.id.clone());
    let p1 = studio.save_project(&pid, input.clone()).unwrap();
    let legacy = serde_json::to_value(&p1.style).unwrap();
    assert!(
        legacy.get("paletteStrength").is_none()
            && legacy.get("secondaryStyleReferenceId").is_none()
            && legacy.get("useStyleSwatches").is_none()
    );
    let p1_prompt = studio
        .preview(&pid, &styled("real"))
        .unwrap()
        .remove(0)
        .prompt;
    input.style.palette_strength = 100;
    studio.save_project(&pid, input).unwrap();
    let corrected = finish(
        &studio,
        &pid,
        Batch {
            version: 3,
            ..styled("real")
        },
    );
    assert_eq!(corrected.palette_strength, 100);
    assert_eq!(corrected.prompt, p1_prompt);
    let legacy = finish(
        &studio,
        &pid,
        Batch {
            version: 3,
            ..batch("real")
        },
    );
    assert_eq!(legacy.palette_strength, 0);
    assert!(!legacy.prompt.contains("Image 1"));
    assert_eq!(legacy.reference_ids().count(), 0);
    let json = serde_json::to_value(&legacy).unwrap();
    assert!(
        json.get("paletteStrength").is_none()
            && json.get("secondaryStyleReferenceId").is_none()
            && json.get("useStyleSwatches").is_none()
    );
}

#[test]
fn swatches_replace_only_the_image_direction_and_keep_the_original_pair_revision() {
    let (_root, studio, pid) = open();
    let a = import_reference(&studio, &pid);
    let b = landscape(&studio, &pid);
    let mut settings = art();
    settings.style.use_style_swatches = true;
    assert!(studio.save_project(&pid, settings.clone()).is_err());
    settings.style.style_reference_id = Some(a.id.clone());
    assert!(studio.save_project(&pid, settings).is_err());
    let mut paired = pair(&a.id, &b.id, 55);
    studio.save_project(&pid, paired.clone()).unwrap();
    paired.style.use_style_swatches = true;
    let current = studio.save_project(&pid, paired).unwrap();
    assert_eq!(
        serde_json::to_value(&current.style).unwrap()["useStyleSwatches"],
        true
    );
    let original = finish(&studio, &pid, styled("real"));
    assert!(!original.use_style_swatches);
    assert!(
        original
            .prompt
            .starts_with("Create a new illustration. Use Image 1 (character)")
    );
    let swatches = finish(
        &studio,
        &pid,
        Batch {
            version: 3,
            prompt: original.prompt.clone(),
            ..styled("real")
        },
    );
    assert!(swatches.use_style_swatches);
    assert_eq!(
        swatches.prompt,
        format!(
            "Paint one entirely new continuous illustration. The two style studies in Images 1 and 2 are only samples of paper, line quality, brushwork and color. Use the following subject and layout.\nA keeper.\n{BLOCK}"
        )
    );
    let back = Batch {
        prompt: swatches.prompt.clone(),
        ..styled("real")
    };
    assert_eq!(
        studio.preview(&pid, &back).unwrap()[0].prompt,
        original.prompt
    );
    let legacy = finish(
        &studio,
        &pid,
        Batch {
            version: 3,
            ..batch("real")
        },
    );
    assert!(!legacy.use_style_swatches);
    let restored = studio
        .restore_project(&studio.backup_project(&pid).unwrap().id)
        .unwrap();
    assert!(restored.style.use_style_swatches);
    assert!(
        !studio
            .job(&restored.id, &original.id)
            .unwrap()
            .use_style_swatches
    );
    assert!(
        studio
            .job(&restored.id, &swatches.id)
            .unwrap()
            .use_style_swatches
    );
}

#[test]
fn identity_and_background_content_precede_the_two_styles() {
    let (_root, studio, pid) = open();
    let a = import_reference(&studio, &pid);
    let b = landscape(&studio, &pid);
    studio.save_project(&pid, pair(&a.id, &b.id, 25)).unwrap();
    let mut swatches = pair(&a.id, &b.id, 25);
    swatches.style.use_style_swatches = true;
    studio.save_project(&pid, swatches).unwrap();
    for mode in [None, Some("pose"), Some("outfit"), Some("expression")] {
        let source = if mode.is_some() { &a } else { &b };
        let request = Batch {
            kind: if mode.is_some() {
                "character"
            } else {
                "background"
            }
            .into(),
            reference_id: Some(source.id.clone()),
            identity: mode.map(|m| Identity {
                anchor_id: source.id.clone(),
                mode: m.into(),
                face: PortraitCrop {
                    x: 300,
                    y: 50,
                    size: 200,
                },
                regions: vec![],
            }),
            width: source.width,
            height: source.height,
            ..styled("real")
        };
        let expected = if matches!(mode, Some("pose" | "outfit")) {
            "Use Image 3 (character) and Image 4 (environment)"
        } else {
            "Use Image 2 (character) and Image 3 (environment)"
        };
        let mut samples = request.clone();
        samples.version = 3;
        let p = studio.preview(&pid, &samples).unwrap().remove(0).prompt;
        let slots = if matches!(mode, Some("pose" | "outfit")) {
            "Images 3 and 4"
        } else {
            "Images 2 and 3"
        };
        assert!(p.contains(&format!("The two style studies in {slots}")));
        assert!(!p.contains("(character) and Image"));
        let j = finish(&studio, &pid, request);
        assert!(j.prompt.starts_with(expected));
        assert_eq!(j.style_reference_ids().collect::<Vec<_>>(), [&a.id, &b.id]);
        assert_eq!(j.reference_ids().count(), 2);
        assert_eq!(studio.rights(&pid, &j.id).unwrap().sources.len(), 6);
    }
}

#[test]
fn both_kinds_depend_on_secondary_source_without_inheriting_its_locks() {
    let (_root, studio, pid) = open();
    let source = landscape(&studio, &pid);
    let first = import_reference(&studio, &pid);
    let parent = finish(
        &studio,
        &pid,
        Batch {
            kind: "background".into(),
            reference_id: Some(source.id.clone()),
            scene: [("place".into(), "Lighthouse".into())].into(),
            ..batch("real")
        },
    );
    let second = promote(&studio, &pid, &parent.id);
    studio
        .save_project(&pid, pair(&first.id, &second.id, 85))
        .unwrap();
    assert!(studio.trash_asset(&pid, &parent.id).is_err());
    let mut jobs = vec![];
    for kind in ["character", "background"] {
        let j = finish(
            &studio,
            &pid,
            Batch {
                kind: kind.into(),
                ..styled("real")
            },
        );
        assert!(j.parent_job_id.is_none() && j.scene.is_empty());
        assert!(!j.prompt.contains("Lighthouse"));
        let rights = studio.rights(&pid, &j.id).unwrap();
        for key in [
            format!("reference:{}", source.id),
            format!("asset:{}", parent.id),
            format!("reference:{}", first.id),
        ] {
            assert!(rights.sources.iter().any(|r| r.key == key));
        }
        jobs.push(j);
    }
    studio.enqueue_batch(&pid, styled("real")).unwrap();
    let pending = claim(&studio, &pid);
    let revoke = RightsInput {
        status: "revoked".into(),
        ..approval(&format!("reference:{}", source.id))
    };
    studio.record_rights(&pid, &jobs[0].id, revoke).unwrap();
    assert!(
        studio
            .record_prompt(&pid, &pending.id, "test", 8188)
            .is_err()
    );
    studio.fail(&pid, &pending.id, "failed", false).unwrap();
    assert!(studio.retry_job(&pid, &pending.id).is_err());
    assert!(
        studio
            .save_project(&pid, pair(&first.id, &second.id, 85))
            .is_err()
    );
    assert!(studio.preview(&pid, &styled("real")).is_err());
    assert!(studio.enqueue_batch(&pid, styled("real")).is_err());
}

#[test]
fn backup_rejects_corrupt_secondary_reference_ancestry_and_palette() {
    let (_root, studio, pid) = open();
    let a = import_reference(&studio, &pid);
    let b = landscape(&studio, &pid);
    studio.save_project(&pid, pair(&a.id, &b.id, 20)).unwrap();
    let j = finish(&studio, &pid, styled("real"));
    let cycle = promote(&studio, &pid, &j.id);
    studio.save_project(&pid, art()).unwrap();
    let conn = rusqlite::Connection::open(studio.project_dir(&pid).unwrap().join("project.sqlite"))
        .unwrap();
    for bad in [
        pair(&a.id, &Uuid::new_v4().to_string(), 30),
        pair(&a.id, &cycle.id, 30),
        pair(&a.id, &b.id, 150),
    ] {
        conn.execute(
            "UPDATE style_revisions SET input_json=?1 WHERE version=2",
            [serde_json::to_string(&bad).unwrap()],
        )
        .unwrap();
        assert!(studio.backup_project(&pid).is_err());
    }
}
