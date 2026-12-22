//! Each outfit has a stable full-body reference. Expression edits can also
//! preserve the exact pixels of an approved pose around the face.
use crate::{
    Batch, CHARACTER_VIEWS, Error, Identity, MAX_REAR_PATCHES, MAX_REFERENCE_AXIS, PortraitCrop,
    Result, Studio,
    queue::{job, paused},
    rear_aspect_fits,
};
use rusqlite::{TransactionBehavior::Immediate, params};
use serde::{Deserialize, Serialize};

const WALK: &str = "Full body, dynamic walking pose, mid-stride.";
const RUN: &str = "Full body, running pose with natural balance.";

impl Identity {
    /// Validate the immutable recipe again when rebuilding a stored workflow.
    pub fn valid_for(&self, view: &str, reference_id: Option<&str>) -> bool {
        if reference_id != Some(self.anchor_id.as_str())
            || !self.face.fits(MAX_REFERENCE_AXIS, MAX_REFERENCE_AXIS)
        {
            return false;
        }
        match self.mode.as_str() {
            "pose" => self.regions.is_empty() && matches!(view.trim(), "" | WALK | RUN),
            "expression" => {
                self.regions.is_empty()
                    && (view.trim().is_empty() || CHARACTER_VIEWS[3..].contains(&view.trim()))
            }
            "outfit" => {
                view.trim().is_empty()
                    && self.regions.len() <= MAX_REAR_PATCHES
                    && self.regions.iter().all(|r| r.valid())
            }
            _ => false,
        }
    }

    pub fn fits(
        &self,
        source_width: u32,
        source_height: u32,
        out_width: u32,
        out_height: u32,
    ) -> bool {
        self.face.fits(source_width, source_height)
            && rear_aspect_fits(source_width, source_height, out_width, out_height)
    }

    pub(super) fn validate(&self, batch: &Batch) -> Result<()> {
        if batch.kind != "character"
            || batch.portrait_crop.is_some()
            || batch.face_mask.is_some()
            || batch.mirror_rear
            || !batch.rear_patches.is_empty()
            || batch
                .views
                .iter()
                .any(|v| !self.valid_for(v, batch.reference_id.as_deref()))
        {
            return Err(Error::Invalid(
                "동일 인물의 기준본과 얼굴 영역을 확인하세요. 포즈는 걷기·달리기, 표정은 미소·놀람·찡그림 또는 직접 입력을 지원합니다. 의상은 기본 자세만 지원합니다.",
            ));
        }
        Ok(())
    }

    pub(super) fn prompt(&self, view: &str, edit: &str) -> String {
        if self.mode == "expression" {
            // Reuse the portrait preset IDs, but never ask the face-only
            // pass to reframe the crop or to draw shoulders.
            let expression = if view == CHARACTER_VIEWS[3] {
                " Give the character a gentle, natural smile with lifted lip corners and slightly raised cheeks."
            } else if view == CHARACTER_VIEWS[4] {
                " Show mild surprise with both eyebrows lifted, slightly wider eyelids and parted lips. Keep the irises and pupils the same size."
            } else if view == CHARACTER_VIEWS[5] {
                " Show a serious frown with knitted brows and downturned lips."
            } else {
                ""
            };
            return format!(
                "Edit only the facial expression in this close-up portrait.{expression} {edit} Keep the exact crop, head position and size, gaze direction, jawline, eye color, nose, hairstyle, accessories, lighting and illustration style. Preserve all other details."
            );
        }
        let view = if view.is_empty() {
            String::new()
        } else {
            format!(" {view}")
        };
        let change = if self.mode == "outfit" {
            "Change only the clothes. Keep the original pose, head position, hands, equipment and background exactly in place."
        } else {
            "Change only the body pose. Keep the same outfit, accessories, equipment and attachment points."
        };
        format!(
            "Edit the full-body character in image 1. Image 2 is a close-up of the same face. {change} {edit}{view} Show one full-body figure from head to feet. Keep the face looking straight at the viewer with the same expression, eye shape and color, jawline, hairline and hairstyle as image 2. Preserve the original body proportions, scale and art style."
        )
    }
}

/// Only identity checks store structured data in the existing verdict field.
/// Ordinary checks, pending jobs and historical records retain their text.
#[derive(Serialize, Deserialize)]
pub(super) struct IdentityCheck {
    pub issue: Option<String>,
    pub score: u32,
    pub matched: Option<PortraitCrop>,
}

impl IdentityCheck {
    pub fn label(&self) -> String {
        let title = match &self.issue {
            Some(reason) => format!("수동 검수 필요 · {reason}"),
            None => "얼굴 비교 통과".into(),
        };
        if self.matched.is_some() {
            format!("{title} · 유사도 지표 {}/100", self.score)
        } else {
            title
        }
    }
}

impl Studio {
    /// Finalize exactly once. Poor matches must go to human review, never
    /// schedule a new generation or change the approved anchor automatically.
    pub fn record_identity_check(
        &self,
        pid: &str,
        jid: &str,
        issue: Option<&str>,
        score: u32,
        matched: Option<PortraitCrop>,
    ) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        let current = job(&tx, jid)?;
        if current.identity.is_none() {
            return Err(Error::State);
        }
        if paused(&tx)?
            || current.state != "succeeded"
            || current.trashed_at.is_some()
            || current.quality.as_deref() != Some("검사 대기")
        {
            return Ok(());
        }
        if score > 100 || matched.is_some_and(|r| !r.fits(current.width, current.height)) {
            return Err(Error::Invalid(
                "얼굴 비교 점수 또는 출력 좌표가 올바르지 않습니다.",
            ));
        }
        let check = IdentityCheck {
            issue: issue.map(str::to_owned).or_else(|| {
                matched
                    .is_none()
                    .then(|| "얼굴 영역을 찾지 못했습니다.".into())
            }),
            score,
            matched,
        };
        tx.execute(
            "UPDATE character_checks SET verdict=?1 WHERE job_id=?2 AND verdict IS NULL",
            params![serde_json::to_string(&check)?, jid],
        )?;
        tx.execute("UPDATE jobs SET sequence=sequence+1 WHERE id=?1", [jid])?;
        tx.commit()?;
        Ok(())
    }
}
