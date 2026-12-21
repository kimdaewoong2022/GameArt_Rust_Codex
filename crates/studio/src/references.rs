use std::{
    fs,
    io::{self, Seek, Write},
    path::PathBuf,
};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior::Immediate, params};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::{Error, Reference, Result, Studio, check_file, check_id, dir, id, now};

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

const SELECT: &str =
    "SELECT id,name,width,height,sha256,rights_confirmed,created_at FROM reference_images";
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
    })
}

fn confirmed(conn: &Connection, rid: &str) -> Result<Reference> {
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
        tx.execute(
            "INSERT INTO reference_images(id,name,width,height,sha256,rights_confirmed,created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![rid, name, width, height, sha256, rights_confirmed, now()],
        )?;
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
            "{SELECT} WHERE rights_confirmed=1 ORDER BY rowid DESC"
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
        confirmed(conn, rid)?;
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
