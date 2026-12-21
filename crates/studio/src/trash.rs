//! Reversible removal of generated candidates. A tombstone never changes file paths.
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior::Immediate, params};
use sha2::{Digest, Sha256};

use crate::{
    Error, MAX_REFERENCE_PNG, Result, Studio, check_file, check_id, dir, id, now, queue::job,
};

pub(super) const TRASHED: Error = Error::Invalid("휴지통에 있는 이미지입니다. 먼저 복원하세요.");

pub(super) fn ensure_visible(conn: &Connection, jid: &str) -> Result<()> {
    if conn
        .prepare("SELECT 1 FROM trashed_assets WHERE job_id=?1")?
        .exists([jid])?
    {
        return Err(TRASHED);
    }
    Ok(())
}

fn verified(path: &Path, sha: &str) -> Result<File> {
    check_file(path)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Allow other readers, but keep the file stable until the database commit.
        options.share_mode(1);
    }
    let mut file = options.open(path)?;
    let mut hash = Sha256::new();
    let count = io::copy(&mut file.by_ref().take(MAX_REFERENCE_PNG + 1), &mut hash)?;
    if !(1..=MAX_REFERENCE_PNG).contains(&count) || format!("{:x}", hash.finalize()) != sha {
        return Err(Error::Invalid(
            "HASH_MISMATCH · 원본 또는 기준본 사본이 변경되어 복원할 수 없습니다.",
        ));
    }
    Ok(file)
}

impl Studio {
    pub fn trash_asset(&self, pid: &str, jid: &str) -> Result<()> {
        check_id(jid)?;
        let mut conn = self.connection(pid)?;
        // Serialize with enqueue, promotion, publication and review writes. Even a failed
        // child can be retried; cancelled and finished simulations cannot consume the source.
        let tx = conn.transaction_with_behavior(Immediate)?;
        let j = job(&tx, jid)?;
        if j.state != "succeeded"
            || j.mode != "real"
            || j.output.is_none()
            || j.trashed_at.is_some()
        {
            return Err(Error::Invalid(
                "완료된 실제 생성 이미지만 휴지통으로 옮길 수 있습니다.",
            ));
        }
        let dependent = tx
            .prepare(
                "SELECT 1 FROM jobs child JOIN recipes r ON r.batch_id=child.batch_id
             LEFT JOIN lineage l ON l.batch_id=r.batch_id
             LEFT JOIN reference_origins o ON o.reference_id=r.reference_id
             WHERE child.state NOT IN ('cancelled','simulated')
             AND (l.parent_job_id=?1 OR l.revision_of=?1 OR o.parent_job_id=?1)",
            )?
            .exists([jid])?;
        if dependent {
            return Err(Error::Invalid(
                "파생 작업이나 수정본에서 사용한 원본은 휴지통으로 옮길 수 없습니다.",
            ));
        }
        tx.execute(
            "INSERT INTO asset_trash(id,job_id,trashed_at) VALUES(?1,?2,?3)",
            params![id(), jid, now()],
        )?;
        tx.execute("UPDATE jobs SET sequence=sequence+1 WHERE id=?1", [jid])?;
        tx.commit()?;
        Ok(())
    }

    pub fn restore_asset(&self, pid: &str, jid: &str) -> Result<()> {
        check_id(jid)?;
        let mut conn = self.connection(pid)?;
        let read = conn.transaction()?;
        let j = job(&read, jid)?;
        if j.state != "succeeded" || j.mode != "real" || j.trashed_at.is_none() {
            return Err(Error::Invalid(
                "휴지통에 있는 생성 이미지만 복원할 수 있습니다.",
            ));
        }
        let sha = j.output.ok_or(Error::State)?.sha256;
        let ticket: String = read.query_row(
            "SELECT id FROM asset_trash WHERE job_id=?1 AND restored_at IS NULL",
            [jid],
            |r| r.get(0),
        )?;
        let promoted: Option<(String, String)> = read
            .query_row(
                "SELECT i.id,i.sha256 FROM reference_images i
                 JOIN reference_origins o ON i.id=o.reference_id WHERE o.parent_job_id=?1",
                [jid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        read.commit()?;
        // Hash outside the writer lock. A later trash cycle cannot be restored by this call.
        let _original = verified(&self.original_path(pid, jid)?, &sha)?;
        let _reference = if let Some((rid, digest)) = promoted {
            check_id(&rid)?;
            if digest != sha {
                return Err(Error::Invalid("기준본과 원본의 기록이 다릅니다."));
            }
            let file = dir(self.folder(pid)?.join("refs"))?.join(format!("{rid}.png"));
            Some(verified(&file, &sha)?)
        } else {
            None
        };
        let tx = conn.transaction_with_behavior(Immediate)?;
        let changed = tx.execute(
            "UPDATE asset_trash SET restored_at=?1
             WHERE id=?2 AND job_id=?3 AND restored_at IS NULL",
            params![now(), ticket, jid],
        )?;
        if changed != 1 {
            return Err(Error::State);
        }
        tx.execute("UPDATE jobs SET sequence=sequence+1 WHERE id=?1", [jid])?;
        tx.commit()?;
        Ok(())
    }
}
