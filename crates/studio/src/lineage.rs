use rusqlite::{Connection, OptionalExtension};

use crate::{
    Batch, Error, Job, Result, ReviewInput, Studio, check_id, queue::job, references::confirmed,
};

const CHARACTER: &[&str] = &[
    "body",
    "proportions",
    "face",
    "hair",
    "headwear",
    "outfit",
    "ornaments",
    "weapon",
    "weaponSide",
    "equipment",
    "colors",
    "orientation",
];
const BACKGROUND: &[&str] = &[
    "place",
    "camera",
    "time",
    "weather",
    "perspective",
    "foreground",
    "middle",
    "distance",
    "playArea",
];

fn released_locks(batch: &Batch) -> &'static [&'static str] {
    if batch.identity.as_ref().is_some_and(|i| i.mode == "outfit") {
        &["outfit", "ornaments", "colors"]
    } else {
        &[]
    }
}

pub(super) fn prompt(batch: &Batch, feedback: Option<&ReviewInput>) -> Result<String> {
    let mut prompt = batch.prompt.trim().to_owned();
    if prompt.is_empty() {
        return Err(Error::Invalid("프롬프트를 입력하세요."));
    }
    let allowed = if batch.kind == "character" {
        CHARACTER
    } else {
        BACKGROUND
    };
    for (fields, heading, keys) in [
        (&batch.locks, "Preserve these locked details", allowed),
        (
            &batch.scene,
            "Scene",
            if batch.kind == "background" {
                BACKGROUND
            } else {
                &[]
            },
        ),
    ] {
        if fields.is_empty() {
            continue;
        }
        let mut details = Vec::new();
        for (key, value) in fields {
            if !keys.contains(&key.as_str())
                || value.trim().is_empty()
                || value.chars().count() > 500
            {
                return Err(Error::Invalid(
                    "잠금 및 배경 설정 항목을 확인하세요. 각 값은 1~500자입니다.",
                ));
            }
            if batch.locks.get(key).is_some_and(|lock| lock != value) {
                return Err(Error::Invalid(
                    "배경 변경 내용이 기준본의 고정 요소와 충돌합니다.",
                ));
            }
            // Store body and equipment locks on the job, but do not ask the
            // expression pass to draw them inside a close-up of the face.
            if batch
                .identity
                .as_ref()
                .is_some_and(|i| i.mode == "expression")
                && !matches!(key.as_str(), "face" | "hair" | "headwear")
            {
                continue;
            }
            // Standalone previews may still contain the original wardrobe.
            if !released_locks(batch).contains(&key.as_str()) {
                details.push(format!("{key} = {value}"));
            }
        }
        if !details.is_empty() {
            prompt.push_str(&format!(" {heading} ({}).", details.join(", ")));
        }
    }
    if let Some(review) = feedback {
        prompt.push_str(&format!(" Apply this revision. {}", review.notes.trim()));
        if !review.checklist.is_empty() {
            prompt.push_str(&format!(
                " Review these details ({}).",
                review.checklist.join(", ")
            ));
        }
    }
    Ok(prompt)
}

fn inherit(batch: &mut Batch, source: Job) -> Result<()> {
    if source.kind != batch.kind || source.state != "succeeded" || source.trashed_at.is_some() {
        return Err(Error::Invalid(
            "같은 종류의 완료된 작업만 기준본 또는 수정 근거로 사용할 수 있습니다.",
        ));
    }
    for (key, value) in source.locks {
        if released_locks(batch).contains(&key.as_str()) {
            continue;
        }
        if batch.locks.get(&key).is_some_and(|v| v != &value) {
            return Err(Error::Invalid("기준본의 잠금값을 변경할 수 없습니다."));
        }
        batch.locks.insert(key, value);
    }
    for (key, value) in source.scene {
        batch.scene.entry(key).or_insert(value);
    }
    Ok(())
}

impl Studio {
    /// Resolve identity from the registered reference, never from a caller-supplied parent alone.
    pub(super) fn prepare(
        &self,
        conn: &Connection,
        pid: &str,
        batch: &mut Batch,
    ) -> Result<Option<ReviewInput>> {
        if batch.mode == "real" {
            crate::rights::check_planning(conn, &batch.trend_ids)?;
        }
        // Old saved settings can contain the original wardrobe in the draft
        // as well as in the parent recipe. Release only those three fields.
        for &key in released_locks(batch) {
            batch.locks.remove(key);
        }
        let mut feedback = None;
        if let Some(jid) = batch.revision_of.as_deref() {
            check_id(jid)?;
            let previous = job(conn, jid)?;
            let json: Option<String> = conn
                .query_row(
                    "SELECT r.input_json FROM reviews r
               JOIN assets a ON a.id=r.asset_id WHERE a.job_id=?1 ORDER BY r.rowid DESC LIMIT 1",
                    [jid],
                    |row| row.get(0),
                )
                .optional()?;
            if !matches!(
                previous.latest_review_status.as_deref(),
                Some("revision" | "rejected")
            ) {
                return Err(Error::Invalid("수정 요청 또는 반려된 작업을 선택하세요."));
            }
            if batch.reference_id.is_some() && batch.reference_id != previous.reference_id
                || batch.parent_job_id.is_some() && batch.parent_job_id != previous.parent_job_id
            {
                return Err(Error::Invalid(
                    "수정본은 기존 작업과 같은 기준본을 사용해야 합니다.",
                ));
            }
            batch.reference_id = previous.reference_id.clone();
            batch.parent_job_id = previous.parent_job_id.clone();
            inherit(batch, previous)?;
            feedback = Some(serde_json::from_str(&json.ok_or(Error::State)?)?);
        }
        let parent = if let Some(rid) = &batch.reference_id {
            self.checked_reference(conn, pid, rid)?;
            let source = confirmed(conn, rid)?;
            if let Some(identity) = &batch.identity
                && !identity.fits(source.width, source.height, batch.width, batch.height)
            {
                return Err(Error::Invalid(
                    "기준본 안에 64px 이상의 정사각형으로 얼굴을 지정하고 출력 비율은 기준본과 3% 이내로 맞추세요.",
                ));
            }
            if !batch.rear_patches.is_empty()
                && !crate::rear_aspect_fits(source.width, source.height, batch.width, batch.height)
            {
                return Err(Error::Invalid(
                    "후면 보존 영역을 사용하려면 출력 가로세로 비율을 기준본과 3% 이내로 맞추세요.",
                ));
            }
            if let Some(crop) = batch.portrait_crop
                && !crop.fits(source.width, source.height)
            {
                return Err(Error::Invalid(
                    "표정 참조 영역은 원본 안의 64px 이상 정사각형이어야 합니다.",
                ));
            }
            source.parent_job_id
        } else {
            None
        };
        if batch.parent_job_id.is_some() && parent != batch.parent_job_id {
            return Err(Error::Invalid(
                "등록된 참조 이미지와 기준본이 일치하지 않습니다.",
            ));
        }
        if let Some(jid) = parent {
            let source = job(conn, &jid)?;
            if let (Some(edit), Some(parent)) = (&batch.identity, &source.identity)
                && !(parent.mode == "outfit"
                    || (parent.mode == "pose" && edit.mode == "expression"))
            {
                return Err(Error::Invalid(
                    "포즈에서 표정만 바꿀 수 있습니다. 새 포즈나 의상은 채택한 의상 또는 최초 기준본에서 시작하세요.",
                ));
            }
            if source.latest_review_status.as_deref() != Some("approved") {
                return Err(Error::Invalid("기준본의 채택 상태를 확인하세요."));
            }
            inherit(batch, source)?;
            batch.parent_job_id = Some(jid);
        }
        Ok(feedback)
    }
}
