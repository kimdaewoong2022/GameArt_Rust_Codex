use std::{
    collections::HashSet,
    fs,
    io::{self, Seek, Write},
    path::PathBuf,
};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior::Immediate, params};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::{
    Error, Job, PortraitCrop, Reference, Result, Studio, check_file, check_id, dir, id, now,
    queue::job,
};

pub const MAX_REFERENCE_PNG: u64 = 52 * 1024 * 1024;
pub const MAX_REFERENCE_AXIS: u32 = 8192;
pub const MAX_REFERENCE_PIXELS: u32 = 16_777_216;

pub fn validate_reference_size(width: u32, height: u32) -> Result<()> {
    let long = width.max(height);
    let short = width.min(height);
    if short == 0 || long > MAX_REFERENCE_AXIS || long * short > MAX_REFERENCE_PIXELS {
        return Err(Error::Invalid(
            "참조 이미지는 한 변이 1~8,192픽셀이고 전체가 16,777,216픽셀 이하여야 합니다.",
        ));
    }
    if long > 16 * short {
        return Err(Error::Invalid(
            "참조 이미지의 긴 변은 짧은 변의 16배 이하여야 합니다.",
        ));
    }
    Ok(())
}

const SELECT: &str = "SELECT id,name,width,height,sha256,rights_confirmed,created_at,
    (SELECT parent_job_id FROM reference_origins WHERE reference_id=reference_images.id)
     FROM reference_images";
const RIGHTS: Error = Error::Invalid("RIGHTS_BLOCKED · 참조 이미지 사용 권한을 확인하세요.");

fn read_reference(row: &Row<'_>) -> rusqlite::Result<Reference> {
    Ok(Reference {
        id: row.get(0)?,
        name: row.get(1)?,
        width: row.get(2)?,
        height: row.get(3)?,
        sha256: row.get(4)?,
        rights_confirmed: row.get(5)?,
        created_at: row.get(6)?,
        parent_job_id: row.get(7)?,
    })
}

pub(super) fn confirmed(conn: &Connection, rid: &str) -> Result<Reference> {
    check_id(rid)?;
    let reference = conn
        .query_row(&format!("{SELECT} WHERE id=?1"), [rid], read_reference)
        .optional()?
        .ok_or(Error::Invalid(
            "이 프로젝트에 등록한 참조 이미지만 사용할 수 있습니다.",
        ))?;
    if !reference.rights_confirmed {
        return Err(RIGHTS);
    }
    if let Some(parent) = &reference.parent_job_id {
        crate::trash::ensure_visible(conn, parent)?;
    }
    Ok(reference)
}

impl Studio {
    /// The engine supplies decoded, normalized PNG bytes. Never use a display name as a path.
    #[allow(clippy::too_many_arguments)]
    pub fn register_reference(
        &self,
        pid: &str,
        name: &str,
        width: u32,
        height: u32,
        sha256: &str,
        rights_confirmed: bool,
        png: &[u8],
    ) -> Result<Reference> {
        self.store_reference(
            pid,
            name,
            width,
            height,
            sha256,
            rights_confirmed,
            png,
            None,
        )
    }

    fn approved_source(&self, pid: &str, jid: &str) -> Result<Job> {
        let j = self.job(pid, jid)?;
        if j.state != "succeeded"
            || j.trashed_at.is_some()
            || j.latest_review_status.as_deref() != Some("approved")
        {
            return Err(Error::Invalid(
                "채택된 결과만 기준본으로 등록할 수 있습니다.",
            ));
        }
        if let Some(identity) = &j.identity {
            if !identity.valid_for(&j.view, j.reference_id.as_deref()) {
                return Err(Error::State);
            }
            self.reference_path(pid, &identity.anchor_id)?;
        }
        Ok(j)
    }

    /// A style sample uses the exact reviewed pixels, even when the content
    /// anchor for future poses would be an earlier approved output.
    pub fn derive_style_reference(&self, pid: &str, jid: &str) -> Result<Reference> {
        self.promote_output(pid, self.approved_source(pid, jid)?)
    }

    /// Outfits become durable full-body anchors. Neither a new pose nor
    /// an expression on that pose should replace the approved wardrobe.
    pub fn derive_reference(&self, pid: &str, jid: &str) -> Result<Reference> {
        let j = self.approved_source(pid, jid)?;
        if let Some(edit) = &j.identity
            && edit.mode != "outfit"
        {
            let conn = self.connection(pid)?;
            let source = confirmed(&conn, &edit.anchor_id)?;
            if edit.mode == "expression"
                && let Some(parent) = &source.parent_job_id
                && let Some(pose) = job(&conn, parent)?.identity
                && pose.mode == "pose"
            {
                self.checked_reference(&conn, pid, &pose.anchor_id)?;
                return confirmed(&conn, &pose.anchor_id);
            }
            return Ok(source);
        }
        self.promote_output(pid, j)
    }

    /// Use this exact pose for a localized expression edit only. Other
    /// identity edits must go through the stable wardrobe above.
    pub fn derive_expression_reference(&self, pid: &str, jid: &str) -> Result<Reference> {
        let j = self.approved_source(pid, jid)?;
        if !j.identity.as_ref().is_some_and(|edit| edit.mode == "pose") {
            return Err(Error::Invalid("채택한 포즈 변경 결과를 선택하세요."));
        }
        self.promote_output(pid, j)
    }

    /// Follow the immutable pixel lineage, not edits or review feedback.
    /// Coordinates come from the first edit and always belong to its input.
    /// A plain reference has no earlier face to compare against.
    pub fn identity_origin(
        &self,
        pid: &str,
        rid: &str,
    ) -> Result<Option<(Reference, PortraitCrop)>> {
        let conn = self.connection(pid)?;
        self.checked_reference(&conn, pid, rid)?;
        let mut source = confirmed(&conn, rid)?;
        let mut face = None;
        let mut seen = HashSet::new();
        while let Some(parent) = &source.parent_job_id {
            if !seen.insert(parent.clone()) {
                return Err(Error::State);
            }
            let j = job(&conn, parent)?;
            let Some(edit) = j.identity else { break };
            if !edit.valid_for(&j.view, j.reference_id.as_deref()) {
                return Err(Error::State);
            }
            source = confirmed(&conn, &edit.anchor_id)?;
            if !edit.face.fits(source.width, source.height) {
                return Err(Error::State);
            }
            face = Some(edit.face);
        }
        if face.is_some() {
            self.checked_reference(&conn, pid, &source.id)?;
        }
        Ok(face.map(|crop| (source, crop)))
    }

    fn promote_output(&self, pid: &str, j: Job) -> Result<Reference> {
        let jid = j.id.as_str();
        let output = j.output.ok_or(Error::State)?;
        let path = self.original_path(pid, jid)?;
        check_file(&path)?;
        if path.metadata()?.len() > MAX_REFERENCE_PNG {
            return Err(Error::Invalid("기준본이 너무 큽니다."));
        }
        let bytes = fs::read(path)?;
        self.store_reference(
            pid,
            &format!("기준본 {jid}.png"),
            output.width,
            output.height,
            &output.sha256,
            true,
            &bytes,
            Some(jid),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn store_reference(
        &self,
        pid: &str,
        name: &str,
        width: u32,
        height: u32,
        sha256: &str,
        rights_confirmed: bool,
        png: &[u8],
        parent: Option<&str>,
    ) -> Result<Reference> {
        if !rights_confirmed {
            return Err(RIGHTS);
        }
        let name = name.trim();
        if matches!(name, "" | "." | "..")
            || name.contains(['/', '\\', ':'])
            || name.chars().any(char::is_control)
            || name.chars().count() > 255
        {
            return Err(Error::Invalid(
                "경로를 제외한 참조 이미지 파일명을 확인하세요.",
            ));
        }
        validate_reference_size(width, height)?;
        if png.len() as u64 > MAX_REFERENCE_PNG || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(Error::Invalid("참조 이미지 형식과 크기를 확인하세요."));
        }
        let mut conn = self.connection(pid)?;
        let folder = self.folder(pid)?;
        let mut file = NamedTempFile::new_in(dir(folder.join("staging"))?)?;
        file.write_all(png)?;
        file.as_file().sync_all()?;
        file.rewind()?;
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash)?;
        if format!("{:x}", hash.finalize()) != sha256 {
            return Err(Error::Invalid(
                "HASH_MISMATCH · 참조 이미지 저장 중 파일이 변경되었습니다.",
            ));
        }
        let rid = id();
        let target = dir(folder.join("refs"))?.join(format!("{rid}.png"));
        let tx = conn.transaction_with_behavior(Immediate)?;
        if crate::rights::revoked_copy(&tx, sha256, None)? {
            return Err(Error::Invalid(
                "RIGHTS_BLOCKED · 동일한 참조 이미지의 사용 권리가 철회되었습니다.",
            ));
        }
        if let Some(jid) = parent {
            let current = crate::queue::job(&tx, jid)?;
            if current.state != "succeeded"
                || current.trashed_at.is_some()
                || current.latest_review_status.as_deref() != Some("approved")
                || current.output.as_ref().map(|o| o.sha256.as_str()) != Some(sha256)
            {
                return Err(Error::State);
            }
            if let Some(existing) = tx
                .query_row(
                    "SELECT reference_id FROM reference_origins WHERE parent_job_id=?1",
                    [jid],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            {
                let path = self.checked_reference(&tx, pid, &existing)?;
                let reference = confirmed(&tx, &existing)?;
                drop(tx);
                if reference.sha256 != sha256
                    || format!("{:x}", Sha256::digest(fs::read(path)?)) != sha256
                {
                    return Err(Error::Invalid(
                        "HASH_MISMATCH · 기준본 사본이 변경되었습니다.",
                    ));
                }
                return Ok(reference);
            }
        }
        tx.execute(
            "INSERT INTO reference_images(id,name,width,height,sha256,rights_confirmed,created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![rid, name, width, height, sha256, rights_confirmed, now()],
        )?;
        if let Some(jid) = parent {
            tx.execute(
                "INSERT INTO reference_origins(reference_id,parent_job_id) VALUES(?1,?2)",
                params![rid, jid],
            )?;
        }
        let reference = confirmed(&tx, &rid)?;
        file.persist_noclobber(&target).map_err(|e| e.error)?;
        if let Err(error) = tx.commit() {
            fs::remove_file(target)?;
            return Err(error.into());
        }
        Ok(reference)
    }

    pub fn references(&self, pid: &str) -> Result<Vec<Reference>> {
        let conn = self.connection(pid)?;
        let mut stmt = conn.prepare(&format!(
            "{SELECT} WHERE rights_confirmed=1 AND NOT EXISTS (
                SELECT 1 FROM reference_origins o JOIN trashed_assets t ON t.job_id=o.parent_job_id
                WHERE o.reference_id=reference_images.id) ORDER BY rowid DESC"
        ))?;
        Ok(stmt
            .query_map([], read_reference)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn reference(&self, pid: &str, rid: &str) -> Result<Reference> {
        confirmed(&self.connection(pid)?, rid)
    }

    pub fn reference_path(&self, pid: &str, rid: &str) -> Result<PathBuf> {
        self.checked_reference(&self.connection(pid)?, pid, rid)
    }

    pub(super) fn checked_reference(
        &self,
        conn: &Connection,
        pid: &str,
        rid: &str,
    ) -> Result<PathBuf> {
        crate::rights::check_use(conn, rid)?;
        let path = dir(self.folder(pid)?.join("refs"))?.join(format!("{rid}.png"));
        match check_file(&path) {
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Err(Error::Invalid(
                    "REFERENCE_MISSING · 참조 이미지가 누락되었습니다. 원본을 다시 등록하세요.",
                ));
            }
            result => result?,
        }
        if !(1..=MAX_REFERENCE_PNG).contains(&path.metadata()?.len()) {
            return Err(Error::Invalid("참조 이미지 파일 크기를 확인하세요."));
        }
        Ok(path)
    }
}
