use super::*;

#[path = "project_style/image.rs"]
mod image;
#[path = "project_style/pair.rs"]
mod pair;

const BLOCK: &str = "Art style: Opaque gouache. Color palette: navy, cream. Line weight: fine. Lighting: soft. Level of detail: simple. Avoid: text, logos";

fn art() -> ProjectInput {
    ProjectInput {
        style: Style {
            style_reference_id: None,
            secondary_style_reference_id: None,
            palette_strength: 0,
            use_style_swatches: false,
            technique: " Opaque gouache. ".into(),
            palette: "navy, cream".into(),
            line: "fine.".into(),
            lighting: "soft".into(),
            detail: "simple".into(),
            exclusions: "text, logos".into(),
        },
        ..input()
    }
}

fn styled(mode: &str) -> Batch {
    Batch {
        project_style: true,
        version: 2,
        ..batch(mode)
    }
}

#[test]
fn screen_model_rendering_instructions_without_vetoing_negatives_or_object_colors() {
    let style = art().style;
    for proposal in [
        "A pixel-art game.",
        "Render in watercolor.",
        "Cel shaded.",
        "Use a woodcut style.",
    ] {
        assert!(style.check_prompt(proposal).is_err());
        assert!(style.apply_to_prompt(proposal).is_ok());
    }
    for proposal in [
        "A red watercolor shop.",
        "No pixel art or cel shading.",
        "Do not use pixel art.",
        "Avoid pixel art, low-poly forms or woodcut contours.",
        "Use opaque gouache strokes.",
        "Avoid art style: pixel art.",
    ] {
        style.check_prompt(proposal).unwrap();
    }
    assert!(
        style
            .check_prompt("No pixel art. Use photorealism.")
            .is_err()
    );
}

#[test]
fn characters_and_locations_share_the_requested_revision_after_a_project_edit() {
    let (_root, studio, pid) = open();
    studio.save_project(&pid, art()).unwrap();
    studio.save_project(&pid, input()).unwrap();
    assert_eq!(
        studio.style_at(&pid, 2).unwrap().technique,
        art().style.technique
    );
    assert!(studio.style_at(&pid, 4).is_err());
    for (kind, subject, view) in [
        ("character", "A keeper.", "Front."),
        ("character", "A cook.", "Profile."),
        ("background", "A town.", "At night."),
        ("background", "A port.", "In fog."),
    ] {
        let b = Batch {
            kind: kind.into(),
            prompt: subject.into(),
            views: vec![view.into()],
            seeds: vec!["1".into(), "2".into()],
            ..styled("simulation")
        };
        let expected = format!("{subject} {view}\n{BLOCK}");
        assert!(preview_batch(&b).is_err());
        let preview = studio.preview(&pid, &b).unwrap();
        assert!(preview.iter().all(|c| c.prompt == expected));
        studio.enqueue_batch(&pid, b.clone()).unwrap();
        studio.enqueue_batch(&pid, b.clone()).unwrap();
        let attempted_change = Batch {
            project_style: false,
            ..b
        };
        assert!(studio.enqueue_batch(&pid, attempted_change).is_err());
        for c in preview {
            let job = claim(&studio, &pid);
            assert!(job.project_style);
            assert_eq!(job.version, 2);
            assert_eq!(job.base_prompt, subject);
            assert_eq!((job.prompt, job.seed), (expected.clone(), c.seed));
            studio.simulated(&pid, &job.id).unwrap();
        }
    }
    assert_eq!(studio.snapshot(&pid).unwrap().jobs.len(), 8);
}

#[test]
fn matching_manual_fields_are_not_repeated_or_removed_from_recipe() {
    let (_root, studio, pid) = open();
    studio.save_project(&pid, art()).unwrap();
    for previous in [
        BLOCK,
        "Opaque gouache. Opaque gouache.",
        "Color palette: navy, cream. Line weight: fine.. Lighting: soft",
        "lighting: SOFT.",
    ] {
        let mut b = styled("simulation");
        b.prompt = format!("A keeper.\n{previous}");
        b.locks.insert("hair".into(), "silver".into());
        b.views = vec!["Profile.".into()];
        studio.enqueue_batch(&pid, b.clone()).unwrap();
        let job = claim(&studio, &pid);
        assert_eq!(job.base_prompt, b.prompt);
        assert_eq!(
            job.prompt,
            format!("A keeper. Preserve these locked details (hair = silver). Profile.\n{BLOCK}")
        );
        studio.simulated(&pid, &job.id).unwrap();
    }
}

#[test]
fn only_an_exact_standalone_technique_sentence_is_extracted() {
    let mut style = art().style;
    style.technique = "Pixel art.".into();
    let one = style.apply_to_prompt("A local book.").unwrap();
    for text in [
        "A local book. Pixel art.",
        "pixel art.\nA local book.",
        "A local book.\nPixel art",
    ] {
        assert_eq!(style.apply_to_prompt(text).unwrap(), one);
    }
    for text in [
        "A local book in pixel art.",
        "A watercolor shop.",
        "Pixel art supplies fill the desk.",
        "A book. Pixel art.ink on the cover.",
        "Use a sign. No pixel art.",
    ] {
        assert!(style.apply_to_prompt(text).unwrap().starts_with(text));
    }
    let text = "가게. Pixel art. A local book. Pixel art.";
    let result = style.apply_to_prompt(text).unwrap();
    assert!(result.starts_with("가게. A local book.\nArt style: Pixel art."));
    assert_eq!(result.matches("Pixel art.").count(), 1);
    assert_eq!(style.apply_to_prompt(&result).unwrap(), result);
    style.technique = "  ".into();
    assert!(style.apply_to_prompt(text).unwrap().starts_with(text));
}

#[test]
fn conflicting_or_oversize_styles_fail_preview_and_enqueue_atomically() {
    let (_root, studio, pid) = open();
    studio.save_project(&pid, art()).unwrap();
    let reject = |b: Batch| {
        let before = studio.preview(&pid, &b).unwrap_err();
        let after = studio.enqueue_batch(&pid, b).unwrap_err();
        assert_eq!(before.to_string(), after.to_string());
    };
    reject(Batch {
        version: 99,
        ..styled("simulation")
    });
    for clash in [
        "Art style: pixel art",
        "Color palette: red.",
        "Lighting: soft light",
        "Lighting: soft. Lighting: soft.",
    ] {
        reject(Batch {
            prompt: format!("A port. {clash}"),
            ..styled("simulation")
        });
    }
    reject(Batch {
        views: vec!["Front.".into(), "Lighting: harsh".into()],
        ..styled("simulation")
    });
    let mut limit = styled("simulation");
    limit.prompt = "한".repeat(4000 - BLOCK.chars().count() - 1);
    assert_eq!(
        studio.preview(&pid, &limit).unwrap()[0]
            .prompt
            .chars()
            .count(),
        4000
    );
    limit.prompt.push('자');
    reject(limit);
    assert!(studio.snapshot(&pid).unwrap().jobs.is_empty());
    let mut invalid = input();
    invalid.style.technique = "한".repeat(1001);
    assert!(studio.save_project(&pid, invalid).is_err());
}

#[test]
fn legacy_recipes_are_byte_stable_and_empty_styles_add_nothing() {
    let (_root, studio, pid) = open();
    let old = serde_json::to_string(&batch("real")).unwrap();
    assert!(!old.contains("projectStyle"));
    assert!(
        !serde_json::to_string(&input())
            .unwrap()
            .contains("technique")
    );
    let legacy: Batch = serde_json::from_str(&old).unwrap();
    assert_eq!(serde_json::to_string(&legacy).unwrap(), old);
    let before = finish(&studio, &pid, legacy);
    assert!(!before.project_style);
    assert_eq!(before.prompt, "A keeper.");
    let mut blank = input();
    blank.style = serde_json::from_value(serde_json::json!({
        "palette":"","line":"","detail":"","lighting":"","exclusions":"  "
    }))
    .unwrap();
    studio.save_project(&pid, blank).unwrap();
    let after = finish(&studio, &pid, styled("real"));
    assert!(after.project_style);
    assert_eq!(after.prompt, before.prompt);
}

#[test]
fn reference_edits_keep_one_style_through_automatic_retry_and_reduction() {
    let (_root, studio, pid) = open();
    studio.save_project(&pid, art()).unwrap();
    let b = Batch {
        reference_id: Some(import_reference(&studio, &pid).id),
        views: CHARACTER_VIEWS.iter().map(|s| s.to_string()).collect(),
        portrait_crop: Some(PortraitCrop {
            x: 50,
            y: 50,
            size: 300,
        }),
        mirror_rear: true,
        ..styled("real")
    };
    let preview = studio.preview(&pid, &b).unwrap();
    studio.enqueue_character_set(&pid, vec![b]).unwrap();
    studio.save_project(&pid, input()).unwrap();
    for (index, combo) in preview.into_iter().enumerate() {
        let job = finish_next(&studio, &pid);
        assert_eq!(job.prompt, combo.prompt);
        assert!(job.prompt.ends_with(BLOCK));
        assert_eq!(job.prompt.matches("Art style:").count(), 1);
        studio
            .record_check(&pid, &job.id, Ok((index == 3).then_some("표정")))
            .unwrap();
    }
    let retry = claim(&studio, &pid);
    assert!(retry.project_style);
    assert_eq!(
        retry.prompt,
        studio
            .job(&pid, retry.retry_of.as_ref().unwrap())
            .unwrap()
            .prompt
    );
    studio.fail(&pid, &retry.id, "GPU_OOM", false).unwrap();
    let reduced = studio.reduced_job(&pid, &retry.id, 768, 768).unwrap();
    assert_eq!(reduced.prompt, retry.prompt);
    assert_eq!(reduced.version, 2);
    assert!(reduced.project_style);
}
