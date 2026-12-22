//! Directions use the subject's anatomical side. Only known reference-edit
//! presets get camera instructions. Free-form edits and backgrounds stay verbatim.
use crate::{Batch, Result, ReviewInput, is_portrait_view, lineage};

#[derive(Clone, Copy)]
enum Angle {
    Front,
    Left,
    Back,
}

// A weapon and a belt accessory can occupy opposite sides. Never infer
// the grip from a free-form description of the rest of the inventory.
fn weapon_direction(batch: &Batch, angle: Angle) -> String {
    let Some(mount) = batch.locks.get("weaponSide") else {
        return if batch.locks.contains_key("weapon") {
            " Match the reference weapon silhouette, scale, grip and mounting point.".into()
        } else {
            String::new()
        };
    };
    let (left, held) = match mount.trim().to_ascii_lowercase().as_str() {
        "left hand" | "왼손" => (true, true),
        "right hand" | "오른손" => (false, true),
        "left hip" | "왼쪽 허리" => (true, false),
        "right hip" | "오른쪽 허리" => (false, false),
        "back" | "등" => return match angle {
            Angle::Front => " Keep the weapon strapped behind the torso, naturally hidden except where it extends past the silhouette.",
            Angle::Left => " Show the edge of the back-mounted weapon behind the shoulder with the same strap and angle.",
            Angle::Back => " Show the full weapon strapped across the back at its original height and angle, clear of the hands.",
        }.into(),
        _ => return String::new(),
    };
    let position = match (angle, left) {
        (Angle::Front, true) | (Angle::Back, false) => "on the RIGHT of the picture",
        (Angle::Front, false) | (Angle::Back, true) => "on the LEFT of the picture",
        (Angle::Left, true) => "on the visible near side",
        (Angle::Left, false) => "on the far side, partly hidden by the body",
    };
    let side = if left { "left" } else { "right" };
    if held {
        format!(
            " The same weapon is gripped by the {side} hand {position}. Match the handle length, grip height, tip shape and angle exactly."
        )
    } else {
        format!(
            " The weapon stays fastened to the {side} hip {position}. Preserve the length, angle and fittings. Keep hands clear of this weapon."
        )
    }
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
    if let Some(identity) = &batch.identity {
        return Ok(identity.prompt(view, base));
    }
    let hip = hip_side(batch);
    if is_portrait_view(view) {
        // A belt mentioned in a close-up often reappears at the shoulder.
        // Keep it locked in the recipe without asking to draw it inside a face crop.
        let mut portrait = batch.clone();
        if batch.portrait_crop.is_some() {
            if batch.face_mask.is_some() {
                // The non-face pixels come from the original, so avoid prompting
                // for full-body details that can make the model reframe the face.
                portrait
                    .locks
                    .retain(|key, _| matches!(key.as_str(), "hair" | "face" | "headwear"));
            } else {
                portrait.locks.remove("weapon");
                portrait.locks.remove("weaponSide");
                if hip.is_some() {
                    portrait.locks.remove("equipment");
                    portrait.locks.remove("orientation");
                }
            }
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
    let weapon = weapon_direction(batch, angle);
    let lowered_grip = matches!(
        batch.locks.get("weaponSide").map(String::as_str),
        Some("left hand" | "왼손")
    ) && batch.locks.get("weapon").is_some_and(|description| {
        let text = description.to_ascii_lowercase();
        ["thigh", "허벅지"].iter().any(|word| text.contains(word))
            && ["shaft", "handle", "staff", "자루", "손잡이"]
                .iter()
                .any(|word| text.contains(word))
    });
    if matches!(angle, Angle::Left) && lowered_grip {
        let mut visible = batch.clone();
        if hip == Some(false) {
            visible.locks.remove("equipment");
            visible.locks.remove("orientation");
        }
        let text = lineage::prompt(&visible, feedback)?;
        return Ok(format!(
            "Rotate the whole character to a strict side view facing left. Show the entire figure in profile, one visible eye and one shoulder. The near fist stays closed tightly AROUND the same straight handle next to the thigh. The shaft passes through the closed fist. Keep the reference outfit, silhouette, scale and margins. {text}"
        ));
    }
    let placement = match (hip, angle) {
        (Some(true), Angle::Left) => {
            "The left hip accessory is visible on the near side at waist height."
        }
        (Some(false), Angle::Left) => {
            // Explicitly requesting the far accessory tends to duplicate it on
            // the visible hip. Omit this detail from the prompt, not the recipe.
            let mut visible = batch.clone();
            visible.locks.remove("equipment");
            visible.locks.remove("orientation");
            let text = lineage::prompt(&visible, feedback)?;
            return Ok(format!(
                "Side elevation. Turn this entire standing figure exactly 90 degrees facing left, feet parallel, shoulders overlapping, one visible eye. {text} Match the original margins and standing pose. Keep the visible left arm in the same position relative to the hip. The plain belt wraps around the waist. The right hip and all its attachments are completely hidden on the far side.{weapon}"
            ));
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
    if matches!(angle, Angle::Left)
        && matches!(
            batch.locks.get("weaponSide").map(String::as_str),
            Some("left hip" | "왼쪽 허리")
        )
    {
        return Ok(format!(
            "{base} Keep the exact same size and position on the page, including all the empty margin above the head and under the boots. Change only the angle of the same single standing character. {camera} Keep the same proportions, headwear, face, colors and seams. The weapon on the visible left hip is attached to the waist, separate from the hands."
        ));
    }
    let details = if batch.locks.contains_key("ornaments") {
        match angle {
            Angle::Front => {
                " Preserve every clasp, trim line, emblem and seam in the same place and count."
            }
            Angle::Left => {
                " Wrap the same fabric borders and cuff details around the visible side. Keep front fastenings on the front."
            }
            Angle::Back => {
                " Match the number, width and colors of the existing sleeve and hem markings exactly. The center back of the garment and the belt are plain."
            }
        }
    } else {
        ""
    };
    if batch.mirror_rear && crate::is_rear_view(view) {
        let mut rear = batch.clone();
        // Front-only features like a pendant or buckle must stay on the
        // chest, even though the reference has a visible front.
        if let Some(ornaments) = rear.locks.get_mut("ornaments") {
            *ornaments = ornaments
                .split([',', ';'])
                .map(str::trim)
                .filter(|part| {
                    !part
                        .to_ascii_lowercase()
                        .split_whitespace()
                        .any(|w| w == "front")
                        && !part.contains("앞면")
                        && !part.contains("정면")
                })
                .collect::<Vec<_>>()
                .join(", ");
            if ornaments.is_empty() {
                rear.locks.remove("ornaments");
            }
        }
        let base = lineage::prompt(&rear, feedback)?;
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
            "{base} Keep the exact same size and position on the page, including all the empty margin above the head and under the boots. Redraw the back of this figure facing directly away. Replace the face with the back of the {head} and the fronts of clothes and boots with their backs. Leave the silhouette, belt and equipment fixed in their exact original image positions.{gear} {placement} {attachment}{weapon}{details}"
        ));
    }
    Ok(format!(
        "{base} Keep the exact same size and position on the page, including all the empty margin above the head and under the boots. Change only the angle of the same single standing character. {camera} Keep the same proportions, headwear, face, colors and seams. {placement} {attachment}{weapon}{details}"
    ))
}
