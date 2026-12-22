use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{Connection, TransactionBehavior::Immediate, params};
use serde::{Deserialize, Serialize};

use crate::{Error, Result, Studio, id, now, queue::job, references::confirmed};

const MODELS: [(&str, &str); 3] = [
    ("model:flux-2-klein-4b", "FLUX.2 Klein 4B distilled"),
    ("encoder:qwen_3_4b", "Qwen 3 4B 텍스트 인코더"),
    ("vae:flux2-vae", "FLUX.2 VAE"),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RightsInput {
    pub key: String,
    pub status: String,
    pub scope: String,
    pub actor: String,
    pub evidence: String,
    pub origin: String,
    pub expires_at: Option<String>,
    pub attribution: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    #[serde(flatten)]
    pub input: RightsInput,
    pub created_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub key: String,
    pub label: String,
    pub history: Vec<Decision>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Rights {
    pub sources: Vec<Source>,
    pub blockers: Vec<String>,
}

impl RightsInput {
    fn validate(&self) -> Result<()> {
        if !matches!(self.status.as_str(), "approved" | "restricted" | "revoked")
            || !matches!(self.scope.as_str(), "delivery" | "internal")
            || self.actor.trim().is_empty()
            || self.actor.chars().count() > 100
            || self.evidence.trim().is_empty()
            || self.evidence.chars().count() > 4000
            || self.origin.trim().is_empty()
            || self.origin.chars().count() > 4000
            || self.attribution.chars().count() > 4000
        {
            return Err(Error::Invalid(
                "권리 상태, 범위, 담당자, 출처, 검토 근거를 확인하세요.",
            ));
        }
        if let Some(date) = &self.expires_at
            && (date.len() != 10 || NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err())
        {
            return Err(Error::Invalid("유효기간은 YYYY-MM-DD 형식으로 입력하세요."));
        }
        Ok(())
    }

    fn restriction(&self, delivery: bool) -> Option<&'static str> {
        if self.validate().is_err() {
            return Some("검토 기록 오류");
        }
        if self.status == "revoked" {
            return Some("권리 철회");
        }
        if !delivery && self.scope == "delivery" {
            return None;
        }
        if self.status != "approved" {
            return Some("이용 제한");
        }
        if delivery && self.scope != "delivery" {
            return Some("내부 사용만 허용");
        }
        if let Some(date) = &self.expires_at {
            let today = DateTime::<Utc>::from_timestamp_millis(now() as i64)?.date_naive();
            if NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok_and(|d| d < today) {
                return Some("사용 기간 만료");
            }
        }
        None
    }
}

fn history(conn: &Connection, key: &str) -> Result<Vec<Decision>> {
    let mut q = conn.prepare(
        "SELECT input_json,created_at FROM rights_reviews WHERE source_key=?1 ORDER BY rowid DESC",
    )?;
    let mut rows = q.query([key])?;
    let mut decisions = Vec::new();
    while let Some(r) = rows.next()? {
        let input: RightsInput = serde_json::from_str(&r.get::<_, String>(0)?)?;
        if key != input.key {
            return Err(Error::Invalid("권리 기록과 출처가 일치하지 않습니다."));
        }
        decisions.push(Decision {
            input,
            created_at: r.get(1)?,
        });
    }
    Ok(decisions)
}

// An import always receives a new UUID. Match normalized PNG bytes too, so importing
// the same file under another name cannot bypass a revocation attached to a prior copy.
pub(super) fn revoked_copy(conn: &Connection, sha: &str, except: Option<&str>) -> Result<bool> {
    Ok(conn
        .prepare(
            "SELECT 1 FROM reference_images i
         WHERE i.sha256=?1 AND i.id IS NOT ?2 AND
           (SELECT json_extract(d.input_json,'$.status') FROM rights_reviews d
            WHERE d.source_key='reference:'||i.id ORDER BY d.rowid DESC LIMIT 1)='revoked'",
        )?
        .exists(params![sha, except])?)
}

fn sources(conn: &Connection, jid: &str) -> Result<Rights> {
    let mut blockers = Vec::new();
    let mut sources = Vec::new();
    let mut keys = HashSet::new();
    let mut add = |key: String, label: String| -> Result<()> {
        if keys.insert(key.clone()) {
            let history = history(conn, &key)?;
            sources.push(Source {
                key,
                label,
                history,
            });
        }
        Ok(())
    };
    for (key, label) in MODELS {
        add(key.into(), label.into())?;
    }
    // Traverse both content and style pixels, not a rejected draft's text-only
    // feedback. A shared ancestor is valid, a cycle on the current path is not.
    let mut stack = vec![(jid.to_owned(), false)];
    let mut active = HashSet::new();
    let mut visited = HashSet::new();
    while let Some((jid, leaving)) = stack.pop() {
        if leaving {
            active.remove(&jid);
            visited.insert(jid);
            continue;
        }
        if visited.contains(&jid) {
            continue;
        }
        if !active.insert(jid.clone()) {
            return Err(Error::Invalid("기준본 연결에 순환이 있습니다."));
        }
        stack.push((jid.clone(), true));
        let j = job(conn, &jid)?;
        if j.trashed_at.is_some() {
            return Err(crate::trash::TRASHED);
        }
        if j.mode != "real" || j.output.is_none() {
            return Err(Error::Invalid(
                "생성 결과가 있는 작업만 권리를 검토할 수 있습니다.",
            ));
        }
        let kind = if j.kind == "character" {
            "캐릭터"
        } else {
            "배경"
        };
        let label = format!("{kind} · {}", jid.chars().take(8).collect::<String>());
        if j.state != "succeeded" {
            blockers.push(format!("{label} · 원본 확인 필요"));
        }
        if j.latest_review_status.as_deref() != Some("approved") {
            blockers.push(format!("{label} · 미채택"));
        }
        add(format!("asset:{jid}"), label)?;
        for trend in &j.trend_ids {
            let url: String = conn.query_row(
                "SELECT json_extract(input_json,'$.url') FROM trends WHERE id=?1",
                [trend],
                |r| r.get(0),
            )?;
            add(format!("trend:{trend}"), format!("자료 · {url}"))?;
        }
        if j.reference_id.is_none() && j.parent_job_id.is_some() {
            return Err(Error::State);
        }
        for rid in j.reference_ids() {
            let reference = confirmed(conn, rid)?;
            let content = Some(rid) == j.reference_id.as_deref();
            if revoked_copy(conn, &reference.sha256, Some(rid))? {
                blockers.push(format!(
                    "{} · 동일한 참조 이미지의 사용 권리 철회",
                    reference.name
                ));
            }
            if content && reference.parent_job_id != j.parent_job_id {
                return Err(Error::Invalid("기준본 관계를 확인하세요."));
            }
            if let Some(parent) = reference.parent_job_id {
                stack.push((parent, false));
            } else {
                let label = if content {
                    "외부 참조"
                } else {
                    "화풍 참조"
                };
                add(
                    format!("reference:{rid}"),
                    format!("{label} · {}", reference.name),
                )?;
            }
        }
    }
    for source in &sources {
        let reason = match source.history.first() {
            Some(decision) => decision.input.restriction(true),
            None => Some("권리 검토 누락"),
        };
        if let Some(reason) = reason {
            blockers.push(format!("{} · {reason}", source.label));
        }
    }
    Ok(Rights { sources, blockers })
}

pub(super) fn check_use(conn: &Connection, rid: &str) -> Result<()> {
    // Initial import requires explicit permission. A later restriction supersedes it.
    let reference = confirmed(conn, rid)?;
    if revoked_copy(conn, &reference.sha256, Some(rid))? {
        return Err(Error::Invalid(
            "RIGHTS_BLOCKED · 동일한 참조 이미지의 사용 권리가 철회되었습니다.",
        ));
    }
    let denied = if let Some(parent) = reference.parent_job_id {
        let current = job(conn, &parent)?;
        let ledger = sources(conn, &parent)?;
        for source in &ledger.sources {
            if let Some(original) = source.key.strip_prefix("reference:")
                && revoked_copy(conn, &confirmed(conn, original)?.sha256, Some(original))?
            {
                return Err(Error::Invalid(
                    "RIGHTS_BLOCKED · 기준본의 참조 이미지 사용 권리가 철회되었습니다.",
                ));
            }
        }
        current.state != "succeeded"
            || current.latest_review_status.as_deref() != Some("approved")
            || ledger.sources.iter().any(|s| {
                s.history
                    .first()
                    .is_some_and(|d| d.input.restriction(false).is_some())
            })
    } else {
        history(conn, &format!("reference:{rid}"))?
            .first()
            .is_some_and(|d| d.input.restriction(false).is_some())
    };
    if denied {
        return Err(Error::Invalid(
            "RIGHTS_BLOCKED · 기준본 또는 참조물의 사용 권한을 확인하세요.",
        ));
    }
    Ok(())
}

/// Missing delivery evidence blocks delivery only. Explicit revocations also prevent reuse
/// in later generation attempts, including work already waiting in the queue.
pub(super) fn check_planning(conn: &Connection, trends: &[String]) -> Result<()> {
    for key in MODELS
        .iter()
        .map(|(key, _)| key.to_string())
        .chain(trends.iter().map(|t| format!("trend:{t}")))
    {
        if history(conn, &key)?
            .first()
            .is_some_and(|d| d.input.restriction(false).is_some())
        {
            return Err(Error::Invalid(
                "RIGHTS_BLOCKED · 모델 또는 트렌드의 사용 권한을 확인하세요.",
            ));
        }
    }
    Ok(())
}

impl Studio {
    pub fn rights(&self, pid: &str, jid: &str) -> Result<Rights> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction()?;
        sources(&tx, jid)
    }

    pub fn record_rights(&self, pid: &str, jid: &str, input: RightsInput) -> Result<Rights> {
        input.validate()?;
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        if !sources(&tx, jid)?
            .sources
            .iter()
            .any(|s| s.key == input.key)
        {
            return Err(Error::Invalid(
                "이 작업과 연결된 출처만 검토할 수 있습니다.",
            ));
        }
        tx.execute(
            "INSERT INTO rights_reviews(id,source_key,input_json,created_at) VALUES(?1,?2,?3,?4)",
            params![id(), input.key, serde_json::to_string(&input)?, now()],
        )?;
        let updated = sources(&tx, jid)?;
        tx.commit()?;
        Ok(updated)
    }

    /// Mask decisions apply to this exact PNG across all deliveries in the project.
    pub fn mask_rights(&self, pid: &str, digest: &str) -> Result<Rights> {
        mask_report(&self.connection(pid)?, digest)
    }

    pub fn record_mask_rights(&self, pid: &str, input: RightsInput) -> Result<Rights> {
        input.validate()?;
        let digest = input
            .key
            .strip_prefix("mask:")
            .ok_or(Error::Invalid("마스크 키가 잘못되었습니다."))?;
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        tx.execute(
            "INSERT INTO rights_reviews(id,source_key,input_json,created_at) VALUES(?1,?2,?3,?4)",
            params![id(), input.key, serde_json::to_string(&input)?, now()],
        )?;
        let updated = mask_report(&tx, digest)?;
        tx.commit()?;
        Ok(updated)
    }
}

fn mask_report(conn: &Connection, digest: &str) -> Result<Rights> {
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(Error::Invalid("마스크 SHA-256 형식을 확인하세요."));
    }
    let key = format!("mask:{digest}");
    let history = history(conn, &key)?;
    let reason = match history.first() {
        Some(decision) => decision.input.restriction(true),
        None => Some("권리 검토 누락"),
    };
    let label = format!("마스크 · {}", &digest[..12]);
    let blockers = reason
        .into_iter()
        .map(|reason| format!("{label} · {reason}"))
        .collect();
    Ok(Rights {
        sources: vec![Source {
            key,
            label,
            history,
        }],
        blockers,
    })
}
