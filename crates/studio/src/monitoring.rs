//! Attempt-local remote identity, timing measurements and user reconciliation.
use rusqlite::{Connection, OptionalExtension, TransactionBehavior::Immediate, params};

use crate::{
    Batch, Error, Job, Progress, ReductionOffer, Result, Studio, id, now,
    queue::{job, paused},
};

// Protect the whole reduction chain, including a grandchild being recovered by prompt ID.
pub(super) fn ensure_no_trial(conn: &Connection, jid: &str) -> Result<()> {
    if conn
        .prepare(
            "WITH family(id) AS (
                 SELECT coalesce((SELECT root_id FROM reduction_trials WHERE job_id=?1),?1)
             )
             SELECT 1 FROM jobs j LEFT JOIN reduction_trials t ON t.job_id=j.id
             WHERE coalesce(t.root_id,j.id)=(SELECT id FROM family)
               AND (j.state NOT IN ('failed','cancelled','succeeded') OR t.decision='pending')",
        )?
        .exists([jid])?
    {
        return Err(Error::Invalid("이미 등록한 축소 작업을 확인하세요."));
    }
    Ok(())
}

// Only jobs that have never been attempted are eligible. Compare with the root
// recipe even if a second OOM caused a smaller trial of the first trial.
fn compatible_jobs(conn: &Connection, trial: &Job) -> Result<Vec<String>> {
    let root: String = conn.query_row(
        "SELECT root_id FROM reduction_trials WHERE job_id=?1",
        [&trial.id],
        |r| r.get(0),
    )?;
    let original = job(conn, &root)?;
    let mut query = conn.prepare(
        "SELECT j.id FROM jobs j
         WHERE j.state='queued' AND j.attempt=0 AND
         (j.batch_id=?1 OR j.batch_id IN (
             SELECT batch_id FROM character_sets WHERE set_id=(
                 SELECT set_id FROM character_sets WHERE batch_id=?1
             )
         ))",
    )?;
    let ids = query.query_map([&original.batch_id], |r| r.get::<_, String>(0))?;
    let mut eligible = Vec::new();
    for id in ids {
        let peer = job(conn, &id?)?;
        if (peer.width, peer.height) != (original.width, original.height)
            || peer.version != original.version
            || peer.low_memory != original.low_memory
            || peer.reference_id != original.reference_id
            || peer.style_reference_id != original.style_reference_id
            || peer.secondary_style_reference_id != original.secondary_style_reference_id
            || peer.palette_strength != original.palette_strength
            || peer.use_style_swatches != original.use_style_swatches
            || (peer.batch_id != original.batch_id && peer.seed != original.seed)
            || (peer.face_mask.is_some() && trial.width != trial.height)
        {
            continue;
        }
        if !peer.rear_patches.is_empty() || peer.identity.is_some() {
            let (w, h) = conn.query_row(
                "SELECT width,height FROM reference_images WHERE id=?1",
                [&peer.reference_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if !crate::rear_aspect_fits(w, h, trial.width, trial.height) {
                continue;
            }
        }
        eligible.push(peer.id);
    }
    Ok(eligible)
}

pub(super) fn offer_reduction(conn: &Connection, trial: &Job) -> Result<()> {
    // A reduced job created before schema v8 has no recorded trial group.
    if conn
        .prepare("SELECT 1 FROM reduction_trials WHERE job_id=?1")?
        .exists([&trial.id])?
        && !compatible_jobs(conn, trial)?.is_empty()
    {
        conn.execute(
            "UPDATE reduction_trials SET decision='pending' WHERE job_id=?1",
            [&trial.id],
        )?;
        conn.execute("UPDATE projects SET paused=1", [])?;
    }
    Ok(())
}

pub(super) fn reduction_offer(conn: &Connection) -> Result<Option<ReductionOffer>> {
    let pending: Option<String> = conn
        .query_row(
            "SELECT t.job_id FROM reduction_trials t JOIN jobs j ON j.id=t.job_id
         WHERE t.decision='pending' AND j.state='succeeded'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(id) = pending else { return Ok(None) };
    let trial = job(conn, &id)?;
    let count = compatible_jobs(conn, &trial)?.len();
    Ok((count > 0).then_some(ReductionOffer {
        job_id: id,
        width: trial.width,
        height: trial.height,
        count,
    }))
}

pub(super) fn persist_prompt(
    conn: &Connection,
    current: &Job,
    prompt_id: &str,
    port: u16,
) -> Result<()> {
    if prompt_id.is_empty()
        || prompt_id.len() > 256
        || port == 0
        || !prompt_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::Invalid("생성 서버의 응답 번호와 포트를 확인하세요."));
    }
    // Once assigned the identity must survive even a dropped POST response.
    let rows = conn.execute(
        "UPDATE attempts SET prompt_id=?1,port=?2 WHERE job_id=?3 AND attempt_no=?4
         AND (prompt_id IS NULL OR (prompt_id=?1 AND port=?2))",
        params![prompt_id, port, current.id, current.attempt],
    )?;
    if rows != 1 {
        return Err(Error::State);
    }
    Ok(())
}

impl Studio {
    pub fn record_prompt(&self, pid: &str, jid: &str, prompt_id: &str, port: u16) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        let j = job(&tx, jid)?;
        if j.mode != "real" || j.state != "submitting" || j.cancel_requested {
            return Err(Error::State);
        }
        // The worker has already checked the bytes before upload. Recheck the latest
        // authorization in the same local transaction that records the POST identity.
        crate::rights::check_planning(&tx, &j.trend_ids)?;
        if let Some(source) = &j.revision_of {
            crate::trash::ensure_visible(&tx, source)?;
        }
        for rid in j.reference_ids() {
            self.checked_reference(&tx, pid, rid)?;
        }
        persist_prompt(&tx, &j, prompt_id, port)?;
        tx.commit()?;
        Ok(())
    }

    pub fn remote(&self, pid: &str, jid: &str) -> Result<Option<(String, u16)>> {
        Ok(self.connection(pid)?.query_row(
            "SELECT t.prompt_id,t.port FROM attempts t JOIN jobs j ON t.job_id=j.id AND t.attempt_no=j.attempt
             WHERE j.id=?1 AND t.prompt_id IS NOT NULL AND j.state!='queued'",
            [jid], |r|Ok((r.get(0)?,r.get(1)?)),
        ).optional()?)
    }

    pub fn attempt_started(&self, pid: &str, jid: &str) -> Result<u64> {
        Ok(self.connection(pid)?.query_row(
            "SELECT t.started_at FROM attempts t JOIN jobs j ON t.job_id=j.id AND t.attempt_no=j.attempt
             WHERE j.id=?1 AND j.state!='queued'",[jid],|r|r.get(0))?)
    }

    pub fn cancel_requested(&self, pid: &str, jid: &str) -> Result<bool> {
        Ok(self.job(pid, jid)?.cancel_requested)
    }

    pub fn update_progress(
        &self,
        pid: &str,
        jid: &str,
        attempt: u32,
        stage: &str,
        done: u32,
        total: u32,
    ) -> Result<()> {
        if stage.is_empty()
            || stage.len() > 64
            || !stage
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || (total != 0 && done > total)
        {
            return Err(Error::Invalid("진행 단계와 진행 수를 확인하세요."));
        }
        let progress = Progress {
            stage: stage.to_owned(),
            done,
            total,
        };
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        let n = tx.execute("UPDATE attempt_metrics SET progress_json=?1 WHERE attempt_id=(
           SELECT t.id FROM attempts t JOIN jobs j ON t.job_id=j.id AND t.attempt_no=j.attempt
           WHERE j.id=?2 AND j.attempt=?3 AND j.state IN ('submitting','submitted','running','saving'))",
           params![serde_json::to_string(&progress)?,jid,attempt])?;
        if n != 1 {
            return Err(Error::State);
        }
        tx.execute("UPDATE jobs SET sequence=sequence+1 WHERE id=?1", [jid])?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_timing(&self, pid: &str, jid: &str, phase: &str, ms: u64) -> Result<()> {
        if !matches!(
            phase,
            "load" | "queue" | "inference" | "save" | "download" | "reconnect"
        ) {
            return Err(Error::Invalid("측정할 수 없는 작업 구간입니다."));
        }
        let n = self.connection(pid)?.execute(
            "UPDATE attempt_metrics SET timings_json=json_set(timings_json,?1,?2) WHERE attempt_id=(
             SELECT t.id FROM attempts t JOIN jobs j ON t.job_id=j.id AND t.attempt_no=j.attempt
             WHERE j.id=?3 AND j.state IN ('submitting','submitted','running','saving','succeeded'))",
            params![format!("$.{phase}"),ms,jid],
        )?;
        if n != 1 {
            return Err(Error::State);
        }
        Ok(())
    }

    pub fn resolve_job(
        &self,
        pid: &str,
        jid: &str,
        action: &str,
        actor: &str,
        reason: &str,
    ) -> Result<()> {
        if actor.trim().is_empty()
            || reason.trim().is_empty()
            || actor.chars().count() > 100
            || reason.chars().count() > 4000
        {
            return Err(Error::Invalid("판정자와 판정 근거를 입력하세요."));
        }
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        let j = job(&tx, jid)?;
        if j.state != "needs_review" || j.output.is_some() {
            return Err(Error::State);
        }
        let (attempt, prompt): (String, Option<String>) = tx.query_row(
            "SELECT id,prompt_id FROM attempts WHERE job_id=?1 AND attempt_no=?2",
            params![jid, j.attempt],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        match action {
            "abandon" => {
                tx.execute(
                    "UPDATE attempts SET finished_at=coalesce(finished_at,?1) WHERE id=?2",
                    params![now(), attempt],
                )?;
                tx.execute("UPDATE jobs SET state='cancelled',sequence=sequence+1,error='수동 종료 · 서버 결과는 납품 대상에서 제외' WHERE id=?1",[jid])?;
            }
            "retry_check" if prompt.is_some() => {
                tx.execute(
                    "UPDATE attempts SET finished_at=NULL WHERE id=?1",
                    [&attempt],
                )?;
                tx.execute("UPDATE jobs SET sequence=sequence+1,error='대기열 재개 시 같은 서버 작업의 이력을 조회합니다.' WHERE id=?1",[jid])?;
            }
            _ => {
                return Err(Error::Invalid(
                    "서버 작업 번호가 있어야 이력을 다시 조회할 수 있습니다.",
                ));
            }
        }
        tx.execute("INSERT INTO resolutions(id,attempt_id,action,actor,reason,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id(),attempt,action,actor,reason,now()])?;
        tx.commit()?;
        Ok(())
    }

    pub fn reduced_job(&self, pid: &str, jid: &str, width: u32, height: u32) -> Result<Job> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        let j = job(&tx, jid)?;
        let json: String = tx.query_row(
            "SELECT batch_json FROM recipes WHERE batch_id=?1",
            [j.batch_id],
            |r| r.get(0),
        )?;
        let original: Batch = serde_json::from_str(&json)?;
        let batch_id = id();
        self.write_batch(
            &tx,
            pid,
            Batch {
                batch_id: batch_id.clone(),
                width,
                height,
                portrait_crop: j.portrait_crop,
                face_mask: j.face_mask,
                mirror_rear: j.mirror_rear,
                rear_patches: j.rear_patches,
                views: vec![j.view],
                seeds: vec![j.seed],
                excluded: Vec::new(),
                ..original
            },
            Some(jid),
        )?;
        let new_id: String =
            tx.query_row("SELECT id FROM jobs WHERE batch_id=?1", [batch_id], |r| {
                r.get(0)
            })?;
        let trial = job(&tx, &new_id)?;
        if trial.prompt != j.prompt {
            return Err(Error::Invalid(
                "원본 작업의 프롬프트가 변경되었습니다. 새 작업으로 등록하세요.",
            ));
        }
        tx.commit()?;
        Ok(trial)
    }

    /// Record the choice atomically. Resuming the queue is a separate user action.
    pub fn resolve_reduction(&self, pid: &str, jid: &str, apply: bool) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        if !paused(&tx)?
            || !tx
                .prepare(
                    "SELECT 1 FROM reduction_trials t JOIN jobs j ON j.id=t.job_id
             WHERE j.id=?1 AND t.decision='pending' AND j.state='succeeded'",
                )?
                .exists([jid])?
        {
            return Err(Error::State);
        }
        if apply {
            let trial = job(&tx, jid)?;
            for id in compatible_jobs(&tx, &trial)? {
                tx.execute(
                    "INSERT INTO reduction_sizes(job_id,trial_id,width,height) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(job_id) DO UPDATE SET trial_id=?2,width=?3,height=?4",
                    params![id, jid, trial.width, trial.height],
                )?;
                tx.execute("UPDATE jobs SET sequence=sequence+1 WHERE id=?1", [id])?;
            }
        }
        tx.execute(
            "UPDATE reduction_trials SET decision=?1 WHERE job_id=?2",
            params![if apply { "apply" } else { "keep" }, jid],
        )?;
        tx.commit()?;
        Ok(())
    }
}
