//! A backup contains a consistent SQLite snapshot and a closed list of project files.
//! Paths from a manifest are never joined blindly to either data directory.
use crate::{
    Error, MIGRATIONS, Project, Result, RightsInput, SUBDIRS, Studio, append_style, check_file,
    check_id, connect, dir, id, now, project,
};
use rusqlite::{Connection, MAIN_DB, TransactionBehavior::Immediate, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};
use tempfile::Builder;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub files: usize,
}

#[derive(Serialize, Deserialize)]
struct Index {
    info: Backup,
    project_id: String,
    sha256: BTreeMap<String, String>,
}

const CORRUPT: Error =
    Error::Invalid("백업 파일, 원본 해시 또는 프로젝트 연결이 일치하지 않습니다.");
const AUX: [&str; 4] = ["evidence", "workflows", "derivatives", "exports"];

fn digest(path: &Path) -> Result<String> {
    check_file(path)?;
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn copy(from: &Path, to: &Path, expected: &str) -> Result<()> {
    check_file(from)?;
    let mut src = File::open(from)?;
    let mut dst = File::create_new(to)?;
    io::copy(&mut src, &mut dst)?;
    dst.sync_all()?;
    drop(dst);
    if digest(to)? != expected {
        return Err(CORRUPT);
    }
    Ok(())
}

fn read_index(folder: &Path, bid: &str) -> Result<Index> {
    let path = folder.join("manifest.json");
    check_file(&path)?;
    let index: Index = serde_json::from_reader(File::open(path)?.take(32 * 1024 * 1024))?;
    check_id(&index.project_id)?;
    if index.info.id != bid || index.info.files != index.sha256.len() {
        return Err(CORRUPT);
    }
    Ok(index)
}

// Media filenames and hashes always originate in the SQLite snapshot.
fn inventory(conn: &Connection) -> Result<BTreeMap<String, String>> {
    if conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? != "ok" {
        return Err(CORRUPT);
    }
    // A job may still refer to any previous version, including one whose
    // style images were removed in a later revision.
    let mut styles = conn.prepare("SELECT input_json FROM style_revisions")?;
    for raw in styles.query_map([], |row| row.get::<_, String>(0))? {
        let input: crate::ProjectInput = serde_json::from_str(&raw?)?;
        input.validate()?;
        input.style.confirmed_images(conn)?;
    }
    // A valid foreign key may still point to the wrong approved version. Check all three
    // records of ancestry and verify that promoted references have identical contents.
    for invalid in [
        "PRAGMA foreign_key_check",
        "SELECT 1 FROM jobs j LEFT JOIN assets a ON a.job_id=j.id
         WHERE j.state='succeeded' AND a.id IS NULL",
        "SELECT 1 FROM style_revisions s
         JOIN reference_origins o ON o.reference_id IN (json_extract(s.input_json,'$.style.styleReferenceId'),
                                                       json_extract(s.input_json,'$.style.secondaryStyleReferenceId'))
         JOIN jobs prior ON prior.id=o.parent_job_id
         JOIN recipes r ON r.version=s.version AND json_extract(r.batch_json,'$.projectStyle')
         JOIN jobs child ON child.batch_id=r.batch_id WHERE prior.rowid>=child.rowid",
        "SELECT 1 FROM recipes r LEFT JOIN lineage l ON l.batch_id=r.batch_id
         LEFT JOIN reference_origins o ON r.reference_id=o.reference_id
         WHERE l.parent_job_id IS NOT o.parent_job_id
            OR l.parent_job_id IS NOT json_extract(r.batch_json,'$.parentJobId')
            OR l.revision_of IS NOT json_extract(r.batch_json,'$.revisionOf')",
        "SELECT 1 FROM recipes r JOIN jobs j ON j.batch_id=r.batch_id
         LEFT JOIN character_checks c ON c.job_id=j.id
         WHERE json_extract(r.batch_json,'$.identity') IS NOT NULL AND
            (r.kind != 'character' OR r.reference_id IS NULL
             OR r.reference_id IS NOT json_extract(r.batch_json,'$.identity.anchorId')
             OR (r.mode='real' AND c.job_id IS NULL) OR c.retry_of IS NOT NULL)",
        "SELECT 1 FROM reference_origins o JOIN reference_images i ON i.id=o.reference_id
         JOIN assets a ON a.job_id=o.parent_job_id
         WHERE i.sha256 IS NOT json_extract(a.output_json,'$.sha256')
            OR i.width IS NOT json_extract(a.output_json,'$.width')
            OR i.height IS NOT json_extract(a.output_json,'$.height')",
        "SELECT 1 FROM lineage l JOIN jobs child ON child.batch_id=l.batch_id
         JOIN jobs prior ON prior.id IN (l.parent_job_id,l.revision_of)
         WHERE prior.rowid>=child.rowid",
    ] {
        if conn.prepare(invalid)?.exists([])? {
            return Err(CORRUPT);
        }
    }
    let mut hashes = BTreeMap::new();
    let mut stmt = conn.prepare(
        "SELECT job_id,relative_path,json_extract(output_json,'$.sha256') FROM assets
         UNION ALL SELECT id,'refs/'||id||'.png',sha256 FROM reference_images",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        check_id(&key)?;
        let file: String = row.get(1)?;
        if file != format!("originals/{key}.png") && file != format!("refs/{key}.png") {
            return Err(CORRUPT);
        }
        if hashes.insert(file, row.get(2)?).is_some() {
            return Err(CORRUPT);
        }
    }
    Ok(hashes)
}

fn list_files(root: &Path, rel: &str, files: &mut Vec<String>) -> Result<()> {
    if rel.split('/').count() > 16 {
        return Err(Error::UnsafePath);
    }
    for entry in fs::read_dir(dir(root.join(rel))?)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| Error::UnsafePath)?;
        if name.contains(['\\', '/', ':']) || name.ends_with([' ', '.']) {
            return Err(Error::UnsafePath);
        }
        let child = format!("{rel}/{name}");
        if entry.file_type()?.is_dir() {
            list_files(root, &child, files)?;
        } else {
            check_file(&entry.path())?;
            files.push(child);
        }
    }
    Ok(())
}

fn copy_files(src: &Path, dst: &Path, files: &BTreeMap<String, String>) -> Result<()> {
    for (rel, hash) in files {
        if rel == "project.sqlite" {
            continue;
        }
        let (base, suffix) = rel.split_once('/').ok_or(Error::UnsafePath)?;
        if !(AUX.contains(&base) || matches!(base, "refs" | "originals"))
            || suffix.contains(['\\', ':'])
            || suffix
                .split('/')
                .any(|c| c.is_empty() || c.ends_with([' ', '.']))
        {
            return Err(Error::UnsafePath);
        }
        let mut from = dir(src.join(base))?;
        let mut to = dir(dst.join(base))?;
        let mut pieces = suffix.split('/').peekable();
        while let Some(piece) = pieces.next() {
            from.push(piece);
            to.push(piece);
            if pieces.peek().is_some() {
                dir(from.clone())?;
                if !to.try_exists()? {
                    fs::create_dir(&to)?;
                }
                dir(to.clone())?;
            }
        }
        copy(&from, &to, hash)?;
    }
    Ok(())
}

fn make_folders(path: &Path) -> Result<()> {
    for sub in SUBDIRS {
        fs::create_dir(path.join(sub))?;
    }
    Ok(())
}

// A restored project is a new, independent production context. Historical annotations
// remain available, but the backup cannot prove that a grant is still current.
fn isolate_restored_project(conn: &Connection, bid: &str) -> Result<()> {
    let when = now();
    let mut stmt = conn.prepare(
        "SELECT input_json FROM rights_reviews WHERE rowid IN
        (SELECT max(rowid) FROM rights_reviews GROUP BY source_key)
        AND json_extract(input_json,'$.status')='approved'",
    )?;
    let approvals = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for json in approvals {
        let previous: RightsInput = serde_json::from_str(&json)?;
        let decision = RightsInput {
            status: "restricted".into(),
            actor: "시스템 · 백업 복원".into(),
            evidence: format!(
                "백업 {bid} 복원 시 과거 승인을 보류했습니다. 사용 전에 현재 권리를 다시 검토하세요."
            ),
            expires_at: None,
            ..previous
        };
        conn.execute(
            "INSERT INTO rights_reviews(id,source_key,input_json,created_at) VALUES(?1,?2,?3,?4)",
            params![id(), decision.key, serde_json::to_string(&decision)?, when],
        )?;
    }
    // The source may have executed queued jobs or reconciled remote attempts after
    // this snapshot. Never let two projects submit, resume, or cancel the same work.
    conn.execute("UPDATE attempts SET finished_at=?1,error=coalesce(error,'RESTORED_QUEUE') WHERE finished_at IS NULL",[when])?;
    conn.execute("UPDATE jobs SET state='cancelled',sequence=sequence+1,
        error='RESTORED_QUEUE · 원본 프로젝트와의 중복 실행을 막기 위해 복원된 작업을 취소했습니다. 필요하면 설정을 재사용하세요.'
        WHERE state IN ('queued','submitting','submitted','running','saving','needs_review')
        AND NOT EXISTS (SELECT 1 FROM assets WHERE job_id=jobs.id)",[])?;
    // A successful trial can be waiting for approval before its quality check.
    // Such a check may schedule a new real job when the restored queue resumes.
    conn.execute(
        "UPDATE reduction_trials SET decision='keep' WHERE decision='pending'",
        [],
    )?;
    // Local face comparison never submits more work. Leave it pending so
    // it can run on the restored images when the user resumes the queue.
    conn.execute(
        "UPDATE character_checks SET verdict='수동 검수 필요 · 백업 복원 시 자동 재생성 보류'
         WHERE verdict IS NULL AND job_id IN (
             SELECT j.id FROM jobs j JOIN recipes r ON r.batch_id=j.batch_id
             WHERE j.state='succeeded' AND json_extract(r.batch_json,'$.identity') IS NULL
         )",
        [],
    )?;
    Ok(())
}

impl Studio {
    fn backup_root(&self) -> Result<PathBuf> {
        let path = self.base.parent().ok_or(Error::UnsafePath)?.join("backups");
        match fs::create_dir(&path) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        dir(path)
    }
    pub fn backups(&self) -> Result<Vec<Backup>> {
        let mut list = Vec::new();
        for entry in fs::read_dir(self.backup_root()?)? {
            let entry = entry?;
            let bid = entry.file_name().to_string_lossy().into_owned();
            if check_id(&bid).is_ok() {
                let folder = dir(entry.path())?;
                list.push(read_index(&folder, &bid)?.info);
            }
        }
        list.sort_by_key(|b| std::cmp::Reverse(b.created_at));
        Ok(list)
    }
    pub fn backup_project(&self, pid: &str) -> Result<Backup> {
        let source = self.project_dir(pid)?;
        let root = self.backup_root()?;
        let pending = Builder::new().prefix(".backup-").tempdir_in(&root)?;
        let dst = pending.path();
        make_folders(dst)?;
        // Publication and claims use the same writer guard. Capture the immutable file list
        // along with SQLite, then release the guard before hashing or copying large files.
        let mut guard = self.connection(pid)?;
        let lock = guard.transaction_with_behavior(Immediate)?;
        if lock
            .prepare(
                "SELECT 1 FROM jobs WHERE state IN ('submitting','submitted','running','saving')",
            )?
            .exists([])?
        {
            return Err(Error::Invalid("현재 작업이 끝난 뒤 백업하세요."));
        }
        let path = dst.join("project.sqlite");
        self.connection(pid)?.backup(MAIN_DB, &path, None)?;
        let mut aux_files = Vec::new();
        for folder in AUX {
            list_files(&source, folder, &mut aux_files)?;
        }
        lock.commit()?;
        let snapshot = connect(dst, false)?;
        let name = project(&snapshot)?.name;
        let mut hashes = inventory(&snapshot)?;
        drop(snapshot);
        for file in aux_files {
            let hash = digest(&source.join(&file))?;
            hashes.insert(file, hash);
        }
        copy_files(&source, dst, &hashes)?;
        hashes.insert("project.sqlite".into(), digest(&path)?);
        let info = Backup {
            id: id(),
            name,
            created_at: now(),
            files: hashes.len(),
        };
        let index = Index {
            info: info.clone(),
            project_id: pid.to_owned(),
            sha256: hashes,
        };
        let file = File::create_new(dst.join("manifest.json"))?;
        serde_json::to_writer_pretty(&file, &index)?;
        file.sync_all()?;
        drop(file);
        fs::rename(dst, root.join(&info.id))?;
        Ok(info)
    }
    pub fn restore_project(&self, bid: &str) -> Result<Project> {
        check_id(bid)?;
        let folder = dir(self.backup_root()?.join(bid))?;
        let index = read_index(&folder, bid)?;
        let pending = Builder::new().prefix(".restore-").tempdir_in(&self.base)?;
        let dst = pending.path();
        make_folders(dst)?;
        copy(
            &folder.join("project.sqlite"),
            &dst.join("project.sqlite"),
            index.sha256.get("project.sqlite").ok_or(CORRUPT)?,
        )?;
        let mut conn = connect(dst, false)?;
        let version = conn.pragma_query_value(None, "user_version", |r| r.get::<_, usize>(0))?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        for migration in &MIGRATIONS[version..] {
            tx.execute_batch(migration)?;
        }
        let old = project(&tx)?;
        if old.id != index.project_id {
            return Err(CORRUPT);
        }
        let required = inventory(&tx)?;
        if required
            .iter()
            .any(|(file, sha)| index.sha256.get(file) != Some(sha))
        {
            return Err(CORRUPT);
        }
        copy_files(&folder, dst, &index.sha256)?;
        let new_id = id();
        if index.sha256.keys().any(|name| name.starts_with("exports/")) {
            fs::rename(
                dst.join("exports"),
                dst.join("evidence")
                    .join(format!("archived-exports-{new_id}")),
            )?;
            fs::create_dir(dst.join("exports"))?;
        }
        isolate_restored_project(&tx, bid)?;
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        tx.execute(
            "UPDATE projects SET id=?1,paused=1,active_version=active_version+1 WHERE id=?2",
            params![new_id, old.id],
        )?;
        tx.execute(
            "UPDATE style_revisions SET project_id=?1 WHERE project_id=?2",
            params![new_id, old.id],
        )?;
        let restored = append_style(
            &tx,
            &new_id,
            &crate::ProjectInput {
                name: format!("{} (복원)", old.name.chars().take(990).collect::<String>()),
                genre: old.genre,
                aspect: old.aspect,
                style: old.style,
            },
        )?;
        if inventory(&tx)? != required {
            return Err(CORRUPT);
        }
        tx.commit()?;
        drop(conn);
        fs::rename(dst, self.base.join(&new_id))?;
        Ok(restored)
    }
}
