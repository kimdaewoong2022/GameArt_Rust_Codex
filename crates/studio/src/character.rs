//! Directions use the subject's anatomical side. Only known reference-edit
//! presets get camera instructions. Free-form edits and backgrounds stay verbatim.
use crate::{Batch, Result, ReviewInput, is_portrait_view, lineage};

enum Angle {
    Front,
    Left,
    Back,
}

// Infer only a single unambiguous hip mount. Keep complex gear layouts verbatim.
fn hip_side(batch: &Batch) -> Option<bool> {
    let words = ["orientation", "equipment"]
        .iter()
        .filter_map(|k| batch.locks.get(*k))
        .map(|s| s.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let left = [
        "left hip",
        "left waist",
        "left side of the belt",
        "왼쪽 허리",
        "왼쪽 골반",
        "왼허리",
    ];
    let right = [
        "right hip",
        "right waist",
        "right side of the belt",
        "오른쪽 허리",
        "오른쪽 골반",
        "오른허리",
    ];
    match (
        left.iter().any(|s| words.contains(s)),
        right.iter().any(|s| words.contains(s)),
    ) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

pub(super) fn compose(
    batch: &Batch,
    view: &str,
    base: &str,
    feedback: Option<&ReviewInput>,
) -> Result<String> {
    let ordinary = || {
        if view.is_empty() {
            base.to_owned()
        } else {
            format!("{base} {view}")
        }
    };
    if batch.reference_id.is_none() || batch.kind != "character" {
        return Ok(ordinary());
    }
    let hip = hip_side(batch);
    if is_portrait_view(view) {
        // A belt mentioned in a close-up often reappears at the shoulder.
        // Keep it locked in the recipe without asking to draw it inside a face crop.
        let mut portrait = batch.clone();
        if hip.is_some() && batch.portrait_crop.is_some() {
            portrait.locks.remove("equipment");
            portrait.locks.remove("orientation");
        }
        let text = lineage::prompt(&portrait, feedback)?;
        let frame = if batch.portrait_crop.is_some() {
            "Keep the exact crop, eye line, head size, shoulders, neckline and background of the supplied portrait."
        } else {
            "Frame the same head and shoulders straight on, eyes centered at the same height. Keep lower body accessories outside the portrait."
        };
        return Ok(format!(
            "{view} {text} {frame} Edit only the facial expression. Preserve the face shape, eye color, hairline, headwear, garment details and every visible accessory in its original place."
        ));
    }
    let (angle, camera) = match view {
        "Full-body front view, facing the viewer." => (
            Angle::Front,
            "Straight-on front view, feet forward, looking at the viewer.",
        ),
        "Full-body profile showing the character's own left side." => (
            Angle::Left,
            "Strict left profile, nose and boots pointing to the left of the page. The character's own left side faces the camera.",
        ),
        "Full-body rear view, facing away from the viewer." => (
            Angle::Back,
            "Direct rear view only. Show the back of the head, back of the garment and heels. The face is fully out of sight.",
        ),
        _ => return Ok(ordinary()),
    };
    let placement = match (hip, angle) {
        (Some(true), Angle::Left) => {
            "The left hip accessory is visible on the near side at waist height."
        }
        (Some(false), Angle::Left) => {
            "The right hip accessory stays on the far side, naturally occluded by the body."
        }
        (Some(true), Angle::Front) | (Some(false), Angle::Back) => {
            "The hip accessory stays fixed at the RIGHT edge of the waist as seen by the viewer."
        }
        (Some(false), Angle::Front) | (Some(true), Angle::Back) => {
            "The hip accessory stays fixed at the LEFT edge of the waist as seen by the viewer."
        }
        (None, Angle::Front) => "Match the reference left and right sides exactly.",
        (None, Angle::Left) => {
            "Show near-side equipment in profile. Keep far-side equipment naturally occluded."
        }
        (None, Angle::Back) => {
            "The wearer's left is on the viewer's left, the wearer's right on the viewer's right."
        }
    };
    let attachment = if hip.is_some() {
        "Keep the hip attachment on the waist, separate from the hands."
    } else {
        "Retain the original grip and attachment points."
    };
    if batch.mirror_rear && crate::is_rear_view(view) {
        let head = if batch.locks.contains_key("headwear") {
            "headwear"
        } else {
            "head"
        };
        let gear = batch
            .locks
            .get("equipment")
            .map(|s| {
                format!(
                    " Keep the same {s} clearly visible, attached exactly where it is in the input."
                )
            })
            .unwrap_or_default();
        return Ok(format!(
            "{base} Keep the exact same size and position on the page, including all the empty margin above the head and under the boots. Redraw the back of this figure facing directly away. Replace the face with the back of the {head} and the fronts of clothes and boots with their backs. Leave the silhouette, belt and equipment fixed in their exact original image positions.{gear} {placement} {attachment}"
        ));
    }
    Ok(format!(
        "{base} Keep the exact same size and position on the page, including all the empty margin above the head and under the boots. Change only the angle of the same single standing character. {camera} Keep the same proportions, headwear, face, colors and seams. {placement} {attachment}"
    ))
}
