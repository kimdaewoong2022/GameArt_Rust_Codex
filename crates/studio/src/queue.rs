use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior::Immediate, params};
use std::{
    fs::File,
    io::{BufReader, Seek},
    path::Path,
};

const OUTPUT_MISSING: &str = "OUTPUT_MISSING · 원본 파일을 확인하세요.";

// Only a previously missing local asset needs decoding on startup. Keep the verified
// handle open through the state change so the Windows file cannot be replaced.
fn restored_png(path: &Path, job: &Job) -> Option<File> {
    let output = job.output.as_ref()?;
    output.validate(job).ok()?;
    let mut file = crate::paths::verified_image(path, &output.sha256).ok()?;
    if file.metadata().ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    file.rewind().ok()?;
    let mut reader =
        image::ImageReader::with_format(BufReader::new(&file), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(job.width.min(1536));
    limits.max_image_height = Some(job.height.min(1536));
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    ((image.width(), image.height()) == (job.width, job.height)).then_some(file)
}

fn memory_failure(message: &str) -> bool {
    message.contains("GPU_OOM") || message.contains("RAM_OOM")
}

fn retry_seed(seed: u64, view: &str) -> u64 {
    let offset = crate::CHARACTER_VIEWS
        .iter()
        .position(|v| *v == view.trim())
        .unwrap_or(0);
    seed.wrapping_add(1 + offset as u64)
}

#[test]
fn retry_seeds_are_distinct_even_at_the_seed_limit() {
    let seeds = crate::CHARACTER_VIEWS.map(|v| retry_seed(u64::MAX, v));
    assert_eq!(seeds, [0, 1, 2, 3, 4, 5]);
    assert_eq!(retry_seed(30, "custom"), 31);
}

use crate::{
    Batch, Combo, Error, Job, Output, Result, ReviewInput, Snapshot, Studio, check_file, id,
    model::compose_batch, now, project,
};

const JOB_SQL: &str = "
SELECT j.id, j.batch_id, r.version, r.kind, r.mode, j.view, j.seed_text, j.prompt,
       coalesce(s.width,r.width),coalesce(s.height,r.height),
       j.state, j.sequence, j.attempt, j.error, j.created_at, a.output_json,
       coalesce(json_extract(r.batch_json, '$.trendIds'), '[]'), r.reference_id,
       coalesce(m.cancel_requested,0),m.progress_json,coalesce(m.timings_json,'{}'),d.original_id,
       (SELECT json_extract(v.input_json,'$.status') FROM reviews v WHERE v.asset_id=a.id ORDER BY v.rowid DESC LIMIT 1),
       json_extract(r.batch_json,'$.prompt'),l.parent_job_id,l.revision_of,
       coalesce(json_extract(r.batch_json,'$.locks'),'{}'),coalesce(json_extract(r.batch_json,'$.scene'),'{}'),
       trash.trashed_at,json_extract(r.batch_json,'$.portraitCrop'),
       coalesce(json_extract(r.batch_json,'$.mirrorRear'),0),
       json_extract(r.batch_json,'$.faceMask'),
       coalesce(json_extract(r.batch_json,'$.rearPatches'),'[]'),
       CASE WHEN c.job_id IS NOT NULL THEN coalesce(c.verdict,'검사 대기') END,
       coalesce(c.retry_of,source_check.retry_of),
       coalesce(json_extract(r.batch_json,'$.lowMemory'),0),
       coalesce(json_extract(r.batch_json,'$.projectStyle'),0),
       json_extract(r.batch_json,'$.identity'),
       json_extract(style.input_json,'$.style.styleReferenceId'),
       json_extract(style.input_json,'$.style.secondaryStyleReferenceId'),
       coalesce(json_extract(style.input_json,'$.style.paletteStrength'),0),
       coalesce(json_extract(style.input_json,'$.style.useStyleSwatches'),0)
FROM jobs j JOIN recipes r ON r.batch_id=j.batch_id LEFT JOIN assets a ON a.job_id=j.id
LEFT JOIN style_revisions style ON style.version=r.version AND json_extract(r.batch_json,'$.projectStyle')
LEFT JOIN attempts t ON t.job_id=j.id AND t.attempt_no=j.attempt AND j.state!='queued'
LEFT JOIN attempt_metrics m ON m.attempt_id=t.id
LEFT JOIN reductions d ON d.job_id=j.id
LEFT JOIN reduction_sizes s ON s.job_id=j.id
LEFT JOIN reduction_trials rt ON rt.job_id=j.id
LEFT JOIN character_checks c ON c.job_id=j.id
LEFT JOIN character_checks source_check ON source_check.job_id=rt.root_id
LEFT JOIN lineage l ON l.batch_id=j.batch_id
LEFT JOIN trashed_assets trash ON trash.job_id=j.id";

fn read_job(row: &Row<'_>) -> Result<Job> {
    let identity = row
        .get::<_, Option<String>>(37)?
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    let mut quality: Option<String> = row.get(33)?;
    let mut identity_match = None;
    let mut identity_score = None;
    if identity.is_some()
        && let Some(raw) = quality.as_deref().filter(|v| v.starts_with('{'))
    {
        let check: crate::identity::IdentityCheck = serde_json::from_str(raw)?;
        quality = Some(check.label());
        identity_match = check.matched;
        identity_score = check.matched.map(|_| check.score);
    }
    let view: String = row.get(5)?;
    let mirror_rear = crate::is_rear_view(&view) && row.get::<_, bool>(30)?;
    let rear_patches = if mirror_rear {
        serde_json::from_str(&row.get::<_, String>(32)?)?
    } else {
        Vec::new()
    };
    let (portrait_crop, face_mask) = if crate::is_portrait_view(&view) {
        (
            row.get::<_, Option<String>>(29)?
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
            row.get::<_, Option<String>>(31)?
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?,
        )
    } else {
        (None, None)
    };
    Ok(Job {
        id: row.get(0)?,
        batch_id: row.get(1)?,
        version: row.get(2)?,
        kind: row.get(3)?,
        mode: row.get(4)?,
        view,
        mirror_rear,
        rear_patches,
        portrait_crop,
        face_mask,
        seed: row.get(6)?,
        prompt: row.get(7)?,
        width: row.get(8)?,
        height: row.get(9)?,
        state: row.get(10)?,
        sequence: row.get(11)?,
        attempt: row.get(12)?,
        error: row.get(13)?,
        created_at: row.get(14)?,
        trend_ids: serde_json::from_str(&row.get::<_, String>(16)?)?,
        reference_id: row.get(17)?,
        cancel_requested: row.get(18)?,
        progress: row
            .get::<_, Option<String>>(19)?
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?,
        timings: serde_json::from_str(&row.get::<_, String>(20)?)?,
        reduced_from: row.get(21)?,
        latest_review_status: row.get(22)?,
        base_prompt: row.get(23)?,
        parent_job_id: row.get(24)?,
        revision_of: row.get(25)?,
        locks: serde_json::from_str(&row.get::<_, String>(26)?)?,
        scene: serde_json::from_str(&row.get::<_, String>(27)?)?,
        trashed_at: row.get(28)?,
        quality,
        identity,
        identity_match,
        identity_score,
        retry_of: row.get(34)?,
        low_memory: row.get(35)?,
        project_style: row.get(36)?,
        style_reference_id: row.get(38)?,
        secondary_style_reference_id: row.get(39)?,
        palette_strength: row.get(40)?,
        use_style_swatches: row.get(41)?,
        output: row
            .get::<_, Option<String>>(15)?
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?,
    })
}

pub(super) fn job(conn: &Connection, jid: &str) -> Result<Job> {
    let mut stmt = conn.prepare(&format!("{JOB_SQL} WHERE j.id=?1"))?;
    let mut rows = stmt.query([jid])?;
    read_job(
        rows.next()?
            .ok_or(Error::Invalid("이 프로젝트에 해당 작업이 없습니다."))?,
    )
}

pub(super) fn paused(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT paused FROM projects", [], |r| r.get(0))?)
}

fn active(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM jobs WHERE state IN ('submitting','submitted','running','saving')",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

// An interrupted attempt with a known server ID can only continue by reading its history.
// An ambiguous submission or a terminal failure must not re-enter this path.
fn pending_recovery(conn: &Connection) -> Result<Option<(String, String, u16)>> {
    Ok(conn
        .query_row(
            "SELECT j.id,t.prompt_id,t.port FROM jobs j JOIN attempts t
         ON j.id=t.job_id AND j.attempt=t.attempt_no
         WHERE j.state='needs_review' AND t.finished_at IS NULL AND t.prompt_id IS NOT NULL
         ORDER BY j.rowid LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

enum Event<'a> {
    Cancel,
    Cancelled,
    Retry,
    Submitted(&'a str, u16),
    Resume,
    Running,
    Saving,
    Simulated,
    Saved(&'a Output),
    Failed(&'a str, bool),
}

impl Studio {
    pub fn snapshot(&self, pid: &str) -> Result<Snapshot> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction()?;
        let mut stmt = tx.prepare(&format!("{JOB_SQL} ORDER BY j.rowid"))?;
        let mut rows = stmt.query([])?;
        let mut jobs = Vec::new();
        while let Some(row) = rows.next()? {
            jobs.push(read_job(row)?);
        }
        Ok(Snapshot {
            project: project(&tx)?,
            paused: paused(&tx)?,
            reduction_offer: crate::monitoring::reduction_offer(&tx)?,
            jobs,
        })
    }

    pub fn job(&self, pid: &str, jid: &str) -> Result<Job> {
        job(&self.connection(pid)?, jid)
    }

    pub fn pause_queue(&self, pid: &str, paused: bool) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        if !paused {
            if crate::monitoring::reduction_offer(&tx)?.is_some() {
                return Err(Error::Invalid(
                    "남은 작업에도 축소한 크기를 적용할지 먼저 선택하세요.",
                ));
            }
            // All remaining targets may have been cancelled during the pause.
            tx.execute(
                "UPDATE reduction_trials SET decision='keep' WHERE decision='pending'",
                [],
            )?;
        }
        tx.execute("UPDATE projects SET paused=?1", [paused])?;
        tx.commit()?;
        Ok(())
    }

    pub fn preview_batch(&self, pid: &str, batch: &Batch) -> Result<Vec<Combo>> {
        self.preview(pid, batch)
    }

    pub fn preview(&self, pid: &str, batch: &Batch) -> Result<Vec<Combo>> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction()?;
        let (combos, _) = self.prepare_batch(&tx, pid, &mut batch.clone())?;
        Ok(combos)
    }

    fn prepare_batch(
        &self,
        conn: &Connection,
        pid: &str,
        batch: &mut Batch,
    ) -> Result<(Vec<Combo>, Option<ReviewInput>)> {
        let feedback = self.prepare(conn, pid, batch)?;
        let style = batch
            .project_style
            .then(|| crate::style::revision(conn, pid, batch.version))
            .transpose()?;
        for rid in style.iter().flat_map(|s| s.style_reference_ids()) {
            self.checked_reference(conn, pid, rid)?;
        }
        let combos = compose_batch(batch, feedback.as_ref(), style.as_ref())?;
        Ok((combos, feedback))
    }

    pub fn enqueue_batch(&self, pid: &str, batch: Batch) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        self.write_batch(&tx, pid, batch, None)?;
        tx.commit()?;
        Ok(())
    }

    pub fn enqueue_character_set(&self, pid: &str, batches: Vec<Batch>) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        let set_id = id();
        for batch in batches {
            if batch.mode != "real"
                || batch.kind != "character"
                || batch.reference_id.is_none()
                || batch.identity.is_some()
            {
                return Err(Error::State);
            }
            let bid = batch.batch_id.clone();
            self.write_batch(&tx, pid, batch, None)?;
            tx.execute(
                "INSERT INTO character_sets(batch_id,set_id) VALUES(?1,?2)",
                params![bid, set_id],
            )?;
            tx.execute(
                "INSERT INTO character_checks(job_id) SELECT id FROM jobs WHERE batch_id=?1",
                [bid],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn pending_check(&self, pid: &str) -> Result<Option<Job>> {
        let conn = self.connection(pid)?;
        if paused(&conn)? {
            return Ok(None);
        }
        let jid: Option<String> = conn
            .query_row(
                "SELECT j.id FROM jobs j JOIN character_checks c ON j.id=c.job_id
             WHERE j.state='succeeded' AND c.verdict IS NULL
             AND NOT EXISTS (SELECT 1 FROM trashed_assets WHERE job_id=j.id)
             ORDER BY j.rowid LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        jid.map(|id| job(&conn, &id)).transpose()
    }

    /// Compare only passed siblings of this original batch, including their retries.
    pub fn checked_siblings(&self, pid: &str, jid: &str) -> Result<Vec<Job>> {
        let conn = self.connection(pid)?;
        let mut query = conn.prepare(
            "WITH checked AS (
               SELECT c.job_id,c.verdict,coalesce(parent.root_id,src.retry_of,src.job_id) AS root_id
               FROM character_checks c
               LEFT JOIN reduction_trials trial ON trial.job_id=c.job_id
               JOIN character_checks src ON src.job_id=coalesce(trial.root_id,c.job_id)
               LEFT JOIN reduction_trials parent ON parent.job_id=src.retry_of
             )
             SELECT peer.id FROM checked current_check
             JOIN jobs root ON root.id=current_check.root_id
             JOIN jobs sibling ON sibling.batch_id=root.batch_id AND sibling.view<>root.view
             JOIN checked c ON c.root_id=sibling.id
             JOIN jobs peer ON peer.id=c.job_id
             WHERE current_check.job_id=?1 AND c.verdict='기초 검사 통과'
             AND peer.state='succeeded'
             AND NOT EXISTS (SELECT 1 FROM trashed_assets WHERE job_id=peer.id)
             ORDER BY peer.rowid",
        )?;
        let ids = query.query_map([jid], |r| r.get::<_, String>(0))?;
        ids.map(|id| job(&conn, &id?)).collect()
    }

    pub fn record_check(
        &self,
        pid: &str,
        jid: &str,
        result: std::result::Result<Option<&str>, ()>,
    ) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let mut tx = conn.transaction_with_behavior(Immediate)?;
        let j = job(&tx, jid)?;
        if j.identity.is_some() {
            return Err(Error::State);
        }
        if paused(&tx)? || j.state != "succeeded" || j.trashed_at.is_some() {
            return Ok(());
        }
        if !tx
            .prepare("SELECT 1 FROM character_checks WHERE job_id=?1 AND verdict IS NULL")?
            .exists([jid])?
        {
            return Ok(());
        }
        let verdict = match result {
            Err(_) => "수동 검수 필요 · 이미지 확인 실패".to_owned(),
            Ok(None) => "기초 검사 통과".to_owned(),
            Ok(Some(note)) if j.retry_of.is_none() && j.latest_review_status.is_none() => {
                let raw: String = tx.query_row(
                    "SELECT batch_json FROM recipes WHERE batch_id=?1",
                    [j.batch_id],
                    |r| r.get(0),
                )?;
                let mut batch: Batch = serde_json::from_str(&raw)?;
                let bid = id();
                batch.batch_id = bid.clone();
                batch.width = j.width;
                batch.height = j.height;
                let seed = j.seed.parse::<u64>().map_err(|_| Error::State)?;
                batch.seeds = vec![retry_seed(seed, &j.view).to_string()];
                batch.views = vec![j.view];
                batch.excluded.clear();
                batch.mirror_rear = j.mirror_rear;
                batch.rear_patches = j.rear_patches;
                batch.portrait_crop = j.portrait_crop;
                batch.face_mask = j.face_mask;
                // Rights can change while a successful trial awaits approval. Finalize
                // the check without queuing a retry or starving later simulations.
                let retry = tx.savepoint()?;
                match self.write_batch(&retry, pid, batch, None) {
                    Ok(()) => {
                        retry.execute(
                            "INSERT INTO character_checks(job_id,retry_of)
                             SELECT id,?1 FROM jobs WHERE batch_id=?2",
                            params![jid, bid],
                        )?;
                        retry.commit()?;
                        format!("재생성 등록 · {note}")
                    }
                    Err(Error::Invalid(reason)) if reason.starts_with("RIGHTS_BLOCKED") => {
                        retry.finish()?;
                        format!("수동 검수 필요 · {note} · 권리 제한으로 자동 재생성 보류")
                    }
                    Err(error) => return Err(error),
                }
            }
            Ok(Some(note)) => format!("수동 검수 필요 · {note}"),
        };
        tx.execute(
            "UPDATE character_checks SET verdict=?1 WHERE job_id=?2",
            params![verdict, jid],
        )?;
        tx.execute("UPDATE jobs SET sequence=sequence+1 WHERE id=?1", [jid])?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn write_batch(
        &self,
        tx: &Connection,
        pid: &str,
        mut batch: Batch,
        reduction: Option<&str>,
    ) -> Result<()> {
        let (combos, feedback) = self.prepare_batch(tx, pid, &mut batch)?;
        if !combos.iter().any(|c| c.selected) {
            return Err(Error::Invalid("한 조합 이상 선택하세요."));
        }
        let json = serde_json::to_string(&batch)?;
        if let Some(original) = reduction {
            let previous = job(tx, original)?;
            if previous.state != "failed"
                || previous.mode != "real"
                || previous.low_memory != batch.low_memory
                || !previous.error.as_deref().is_some_and(memory_failure)
                || previous.width < batch.width
                || previous.height < batch.height
                || previous.width * previous.height <= batch.width * batch.height
            {
                return Err(Error::Invalid(
                    "메모리 부족으로 실패한 작업의 크기를 줄여 다시 요청하세요.",
                ));
            }
            crate::monitoring::ensure_no_trial(tx, original)?;
        }
        let existing: Option<String> = tx
            .query_row(
                "SELECT batch_json FROM recipes WHERE batch_id=?1",
                [&batch.batch_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(previous) = existing {
            return if previous == json {
                Ok(())
            } else {
                Err(Error::Invalid(
                    "이미 사용한 일괄 작업 번호입니다. 새 작업으로 등록하세요.",
                ))
            };
        }
        let matched = tx.query_row(
            "SELECT count(*) FROM trends t JOIN json_each(?1, '$.trendIds') i ON t.id=i.value",
            [&json],
            |row| row.get::<_, usize>(0),
        )?;
        if matched != batch.trend_ids.len() {
            return Err(Error::Invalid(
                "이 프로젝트에 등록한 트렌드만 사용할 수 있습니다.",
            ));
        }
        let rows = tx.execute(
            "INSERT INTO recipes(batch_id,version,mode,kind,width,height,batch_json)
             SELECT ?1,version,?2,?3,?4,?5,?6 FROM style_revisions WHERE version=?7 AND project_id=?8",
            params![batch.batch_id, batch.mode, batch.kind, batch.width, batch.height, json, batch.version, pid],
        )?;
        if rows != 1 {
            return Err(Error::Invalid("이 프로젝트에 해당 스타일 버전이 없습니다."));
        }
        if batch.parent_job_id.is_some() || batch.revision_of.is_some() {
            tx.execute("INSERT INTO lineage(batch_id,parent_job_id,revision_of,feedback_json) VALUES(?1,?2,?3,?4)",
                params![batch.batch_id,batch.parent_job_id,batch.revision_of,feedback.as_ref().map(serde_json::to_string).transpose()?])?;
        }
        let created_at = now();
        for c in combos.into_iter().filter(|c| c.selected) {
            let jid = id();
            tx.execute(
                "INSERT INTO jobs(id,batch_id,ordinal,view,seed_text,prompt,created_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![
                    jid,
                    batch.batch_id,
                    c.index,
                    c.view,
                    c.seed,
                    c.prompt,
                    created_at
                ],
            )?;
            if let Some(original) = reduction {
                tx.execute(
                    "INSERT INTO reductions(job_id,original_id) VALUES(?1,?2)",
                    params![jid, original],
                )?;
                tx.execute(
                    "INSERT INTO reduction_trials(job_id,root_id)
                     VALUES(?1,coalesce((SELECT root_id FROM reduction_trials WHERE job_id=?2),?2))",
                    params![jid, original],
                )?;
                // A reduction is not an automatic retry. Keep the check itself on
                // the new job, and read the retry lineage from its original.
                tx.execute(
                    "INSERT INTO character_checks(job_id)
                     SELECT ?1 FROM character_checks WHERE job_id=?2",
                    params![jid, original],
                )?;
            } else if batch.identity.is_some() && batch.mode == "real" {
                tx.execute("INSERT INTO character_checks(job_id) VALUES(?1)", [jid])?;
            }
        }
        Ok(())
    }

    pub fn claim_next(&self, pid: &str, allow_real: bool) -> Result<Option<Job>> {
        self.claim_available(pid, allow_real, allow_real)
    }

    pub fn claim_available(
        &self,
        pid: &str,
        allow_text: bool,
        allow_edit: bool,
    ) -> Result<Option<Job>> {
        self.claim_with_profiles(pid, allow_text, allow_edit, allow_edit)
    }

    /// Commit the attempt and deterministic output prefix before a worker may do any I/O.
    /// Only a simulation may overtake a real job that is waiting for its own graph.
    pub fn claim_with_profiles(
        &self,
        pid: &str,
        allow_text: bool,
        allow_edit: bool,
        allow_low_memory_edit: bool,
    ) -> Result<Option<Job>> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        if paused(&tx)? || active(&tx)?.is_some() || pending_recovery(&tx)?.is_some() {
            return Ok(None);
        }
        let next: Option<(String, bool)> = tx
            .query_row(
                "SELECT j.id,r.mode='simulation' OR CASE
                     WHEN r.reference_id IS NULL AND json_extract(style.input_json,'$.style.styleReferenceId') IS NULL THEN ?1
                     WHEN json_extract(r.batch_json,'$.lowMemory') THEN ?3 ELSE ?2 END
                 FROM jobs j JOIN recipes r ON r.batch_id=j.batch_id
                 LEFT JOIN style_revisions style ON style.version=r.version AND json_extract(r.batch_json,'$.projectStyle')
                 LEFT JOIN reduction_trials trial ON trial.job_id=j.id
                 WHERE j.state='queued'
                 ORDER BY trial.job_id IS NULL, j.rowid LIMIT 1",
                [allow_text, allow_edit, allow_low_memory_edit],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let jid = match next {
            None => return Ok(None),
            Some((jid, true)) => jid,
            Some((_, false)) => {
                let sim: Option<String> = tx
                    .query_row(
                        "SELECT j.id FROM jobs j JOIN recipes r ON r.batch_id=j.batch_id
                     WHERE j.state='queued' AND r.mode='simulation' ORDER BY j.rowid LIMIT 1",
                        [],
                        |r| r.get(0),
                    )
                    .optional()?;
                let Some(id) = sim else { return Ok(None) };
                id
            }
        };
        let mut job = job(&tx, &jid)?;
        job.state = "submitting".to_owned();
        job.sequence += 1;
        job.attempt += 1;
        tx.execute(
            "UPDATE jobs SET state=?1,sequence=?2,attempt=?3 WHERE id=?4 AND state='queued'",
            params![job.state, job.sequence, job.attempt, jid],
        )?;
        let attempt_id = id();
        tx.execute(
            "INSERT INTO attempts(id,job_id,attempt_no,output_prefix,started_at) VALUES(?1,?2,?3,?4,?5)",
            params![attempt_id, jid, job.attempt, format!("gameart/{jid}_{}", job.attempt), now()],
        )?;
        tx.execute(
            "INSERT INTO attempt_metrics(attempt_id) VALUES(?1)",
            [&attempt_id],
        )?;
        tx.commit()?;
        Ok(Some(job))
    }

    pub fn cancel_job(&self, pid: &str, jid: &str) -> Result<()> {
        self.transition(pid, jid, Event::Cancel)
    }

    pub fn cancelled(&self, pid: &str, jid: &str) -> Result<()> {
        self.transition(pid, jid, Event::Cancelled)
    }

    pub fn retry_job(&self, pid: &str, jid: &str) -> Result<()> {
        self.transition(pid, jid, Event::Retry)
    }

    pub fn submitted(&self, pid: &str, jid: &str, prompt_id: &str, port: u16) -> Result<()> {
        self.transition(pid, jid, Event::Submitted(prompt_id, port))
    }

    pub fn resume(&self, pid: &str, jid: &str) -> Result<()> {
        self.transition(pid, jid, Event::Resume)
    }

    pub fn running(&self, pid: &str, jid: &str) -> Result<()> {
        self.transition(pid, jid, Event::Running)
    }

    pub fn saving(&self, pid: &str, jid: &str) -> Result<()> {
        self.transition(pid, jid, Event::Saving)
    }

    pub fn simulated(&self, pid: &str, jid: &str) -> Result<()> {
        self.transition(pid, jid, Event::Simulated)
    }

    pub fn succeed(&self, pid: &str, jid: &str, output: Output) -> Result<()> {
        let path = self.image_path(pid, jid)?;
        check_file(&path)?;
        if path.metadata()?.len() == 0 {
            return Err(Error::Invalid("결과 파일이 비어 있습니다."));
        }
        self.transition(pid, jid, Event::Saved(&output))
    }

    pub fn fail(&self, pid: &str, jid: &str, error: &str, uncertain: bool) -> Result<()> {
        self.transition(pid, jid, Event::Failed(error, uncertain))
    }

    fn transition(&self, pid: &str, jid: &str, event: Event<'_>) -> Result<()> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        let job = job(&tx, jid)?;
        let real = job.mode == "real";
        let mut error = None;
        let mut resume_after_pause = false;
        let next = match (job.state.as_str(), event) {
            ("queued", Event::Cancel) => "cancelled",
            ("submitting" | "submitted" | "running", Event::Cancel)
                if real && !job.cancel_requested =>
            {
                tx.execute(
                    "UPDATE attempt_metrics SET cancel_requested=1 WHERE attempt_id=(
                  SELECT id FROM attempts WHERE job_id=?1 AND attempt_no=?2)",
                    params![jid, job.attempt],
                )?;
                job.state.as_str()
            }
            ("submitting" | "submitted" | "running", Event::Cancelled) if job.cancel_requested => {
                "cancelled"
            }
            ("failed", Event::Retry) => {
                crate::monitoring::ensure_no_trial(&tx, jid)?;
                if let Some(source) = &job.revision_of {
                    crate::trash::ensure_visible(&tx, source)?;
                }
                if real {
                    crate::rights::check_planning(&tx, &job.trend_ids)?;
                }
                for rid in job.reference_ids() {
                    self.checked_reference(&tx, pid, rid)?;
                }
                "queued"
            }
            ("submitting", Event::Submitted(prompt_id, port)) if real => {
                crate::monitoring::persist_prompt(&tx, &job, prompt_id, port)?;
                "submitted"
            }
            ("needs_review", Event::Resume)
                if !paused(&tx)?
                    && active(&tx)?.is_none()
                    && pending_recovery(&tx)?.is_some_and(|(id, _, _)| id == jid) =>
            {
                "submitted"
            }
            ("submitted", Event::Running) => "running",
            ("submitted" | "running", Event::Saving) if !job.cancel_requested => "saving",
            ("submitting", Event::Simulated) if !real => "simulated",
            ("saving", Event::Saved(output)) if real => {
                output.validate(&job)?;
                tx.execute(
                    "INSERT INTO assets(id,job_id,relative_path,output_json,created_at)
                     VALUES(?1,?2,?3,?4,?5)",
                    params![
                        id(),
                        jid,
                        format!("originals/{jid}.png"),
                        serde_json::to_string(output)?,
                        now()
                    ],
                )?;
                "succeeded"
            }
            (
                "submitting" | "submitted" | "running" | "saving",
                Event::Failed(message, uncertain),
            ) => {
                error = Some(message);
                // Never retry a POST. Only allow a user to continue reading a known prompt
                // after the server is back or local storage is available again.
                resume_after_pause = uncertain
                    && job.state != "submitting"
                    && (message.contains("SERVER_OFFLINE")
                        || (job.state == "saving" && message.contains("STORAGE_FULL")));
                // A failed trial must never release its full-size siblings.
                if resume_after_pause
                    || (real && (job.reduced_from.is_some() || memory_failure(message)))
                {
                    tx.execute("UPDATE projects SET paused=1", [])?;
                }
                if uncertain { "needs_review" } else { "failed" }
            }
            _ => return Err(Error::State),
        };
        tx.execute(
            "UPDATE jobs SET state=?1,sequence=sequence+1,error=?2 WHERE id=?3",
            params![next, error, jid],
        )?;
        if next == "succeeded" && job.reduced_from.is_some() {
            crate::monitoring::offer_reduction(&tx, &job)?;
        }
        if !resume_after_pause
            && job.state != "queued"
            && matches!(
                next,
                "succeeded" | "simulated" | "failed" | "needs_review" | "cancelled"
            )
        {
            tx.execute(
                "UPDATE attempts SET finished_at=?1,error=?2 WHERE job_id=?3 AND attempt_no=?4",
                params![now(), error, jid, job.attempt],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn recoverable(&self, pid: &str) -> Result<Option<(Job, String, u16)>> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction()?;
        if !paused(&tx)?
            && active(&tx)?.is_none()
            && let Some((jid, prompt_id, port)) = pending_recovery(&tx)?
        {
            return Ok(Some((job(&tx, &jid)?, prompt_id, port)));
        }
        Ok(None)
    }

    pub(super) fn recover(&self, pid: &str) -> Result<()> {
        let mut conn = self.connection(pid)?;
        if let Some(jid) = active(&conn)? {
            let tx = conn.transaction_with_behavior(Immediate)?;
            let job = job(&tx, &jid)?;
            let (state, error) = if job.mode == "simulation" {
                ("queued", None)
            } else if job.state == "submitting" {
                tx.execute("UPDATE projects SET paused=1", [])?;
                (
                    "needs_review",
                    Some("SUBMIT_UNKNOWN · 제출 여부를 확인하세요."),
                )
            } else {
                (
                    "needs_review",
                    Some("중단된 작업입니다. 서버 이력 확인을 기다립니다."),
                )
            };
            tx.execute(
                "UPDATE jobs SET state=?1,error=?2,sequence=sequence+1 WHERE id=?3",
                params![state, error, jid],
            )?;
            if job.state == "submitting" {
                tx.execute(
                    "UPDATE attempts SET finished_at=?1,error='INTERRUPTED' WHERE job_id=?2 AND attempt_no=?3",
                    params![now(), jid, job.attempt],
                )?;
            }
            tx.commit()?;
        }
        let mut stmt = conn.prepare(
            "SELECT id,state FROM jobs
             WHERE (state='succeeded' OR (state='needs_review' AND error=?1
               AND EXISTS (SELECT 1 FROM assets a WHERE a.job_id=jobs.id
                           AND a.relative_path='originals/'||jobs.id||'.png')))
             AND NOT EXISTS (SELECT 1 FROM trashed_assets t WHERE t.job_id=jobs.id)",
        )?;
        let ids = stmt
            .query_map([OUTPUT_MISSING], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        for (jid, state) in ids {
            if state == "needs_review" {
                let j = job(&conn, &jid)?;
                if j.mode == "real"
                    && let Ok(path) = self.original_path(pid, &jid)
                    && let Some(_verified) = restored_png(&path, &j)
                {
                    let tx = conn.transaction_with_behavior(Immediate)?;
                    let restored = tx.execute(
                        "UPDATE jobs SET state='succeeded',sequence=sequence+1,error=NULL
                         WHERE id=?1 AND state='needs_review' AND error=?2",
                        params![jid, OUTPUT_MISSING],
                    )?;
                    // Restoring a file must not trigger another generation. Local
                    // identity checks never schedule work and can still run.
                    if restored == 1 && j.identity.is_none() {
                        tx.execute(
                            "UPDATE character_checks SET verdict='수동 검수 필요 · 원본 복구 후 자동 재생성 보류'
                             WHERE job_id=?1 AND verdict IS NULL",
                            [jid],
                        )?;
                    }
                    tx.commit()?;
                }
                continue;
            }
            let path = self.original_path(pid, &jid)?;
            if !path.try_exists()? || path.metadata()?.len() == 0 {
                conn.execute(
                    "UPDATE jobs SET state='needs_review',sequence=sequence+1,
                     error=?2 WHERE id=?1",
                    params![jid, OUTPUT_MISSING],
                )?;
            }
        }
        Ok(())
    }
}
