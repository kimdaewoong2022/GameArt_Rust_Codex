//! Game Art Studio의 프로젝트와 영속 작업 대기열.
mod backup;
mod character;
mod identity;
mod lineage;
mod model;
mod monitoring;
mod paths;
mod publication;
mod queue;
mod references;
mod rights;
mod style;
mod trash;

use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub use backup::Backup;
pub use model::*;
use paths::{check_file, check_id, dir, file_if_present, id, lock_root};
pub use references::{
    MAX_REFERENCE_AXIS, MAX_REFERENCE_PIXELS, MAX_REFERENCE_PNG, validate_reference_size,
};
pub use rights::{Decision, Rights, RightsInput, Source};
use rusqlite::{Connection, OpenFlags, TransactionBehavior::Immediate, params};

const SUBDIRS: &[&str] = &[
    "refs",
    "originals",
    "derivatives",
    "thumbs",
    "workflows",
    "evidence",
    "staging",
    "exports",
];
const MIGRATIONS: &[&str] = &[
    include_str!("../../../migrations/001_studio.sql"),
    include_str!("../../../migrations/002_trends.sql"),
    include_str!("../../../migrations/003_reference_images.sql"),
    include_str!("../../../migrations/004_monitoring.sql"),
    include_str!("../../../migrations/005_production.sql"),
    include_str!("../../../migrations/006_asset_trash.sql"),
    include_str!("../../../migrations/007_character_checks.sql"),
    include_str!("../../../migrations/008_reduction_trials.sql"),
];

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error(
        "프로젝트 스타일의 {0} 항목과 중복되거나 충돌합니다. 직접 입력한 해당 문구를 확인하세요."
    )]
    StyleConflict(&'static str),
    #[error("이미 다른 작업실이 이 폴더를 사용 중입니다.")]
    Locked,
    #[error("지원하지 않는 프로젝트 DB 버전({0})입니다. 이 버전을 지원하는 앱으로 여세요.")]
    UnsupportedSchema(i64),
    #[error("프로젝트 경로가 안전하지 않습니다. 링크와 외부 경로를 확인하세요.")]
    UnsafePath,
    #[error("이미 처리된 작업이거나 현재 상태에서 허용되지 않는 요청입니다.")]
    State,
    #[error("STORAGE_FULL · 저장 공간을 확보하세요.")]
    StorageFull,
    #[error("프로젝트 파일 오류 · {0}")]
    Io(#[source] std::io::Error),
    #[error("프로젝트 데이터베이스 오류 · {0}")]
    Db(#[source] rusqlite::Error),
    #[error("프로젝트 기록 형식 오류 · {0}")]
    Json(#[from] serde_json::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) {
            Self::StorageFull
        } else {
            Self::Db(e)
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull {
            Self::StorageFull
        } else {
            Self::Io(e)
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn database_path(folder: &Path, new: bool) -> Result<PathBuf> {
    let path = folder.join("project.sqlite");
    if !new {
        check_file(&path)?;
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        file_if_present(&folder.join(format!("project.sqlite{suffix}")))?;
    }
    Ok(path)
}

fn schema_version(conn: &Connection) -> Result<usize> {
    let version = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))?;
    if !(1..=MIGRATIONS.len() as i64).contains(&version) {
        return Err(Error::UnsupportedSchema(version));
    }
    Ok(version as usize)
}

fn connect(folder: &Path, new: bool) -> Result<Connection> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    if new {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(database_path(folder, new)?, flags)?;
    conn.busy_timeout(Duration::from_secs(3))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "trusted_schema", false)?;
    if new {
        conn.pragma_update(None, "journal_mode", "WAL")?;
    } else {
        schema_version(&conn)?;
    }
    Ok(conn)
}

fn project(conn: &Connection) -> Result<Project> {
    let (id, version, json): (String, u32, String) = conn.query_row(
        "SELECT p.id, s.version, s.input_json FROM projects p
         JOIN style_revisions s ON p.id = s.project_id AND p.active_version = s.version",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    parse_style(id, version, &json)
}

fn parse_style(id: String, version: u32, json: &str) -> Result<Project> {
    let ProjectInput {
        name,
        genre,
        aspect,
        style,
    } = serde_json::from_str(json)?;
    Ok(Project {
        id,
        name,
        genre,
        aspect,
        style,
        version,
    })
}

fn append_style(conn: &Connection, pid: &str, input: &ProjectInput) -> Result<Project> {
    conn.execute(
        "INSERT INTO style_revisions(id,project_id,version,input_json,created_at)
         SELECT ?1,id,active_version,?2,?3 FROM projects WHERE id=?4",
        params![id(), serde_json::to_string(input)?, now(), pid],
    )?;
    project(conn)
}

/// The lifetime lock protects crash recovery from a second application instance.
/// Each operation owns a short-lived SQLite connection and can run from a worker thread.
pub struct Studio {
    base: PathBuf,
    _owner: File,
    unsupported: BTreeMap<String, i64>,
    unavailable: BTreeMap<String, &'static str>,
}

impl Studio {
    pub const SCHEMA_VERSION: usize = MIGRATIONS.len();

    pub fn unsupported_projects(&self) -> &BTreeMap<String, i64> {
        &self.unsupported
    }

    pub fn open(base: &Path) -> Result<Self> {
        let owner = lock_root(base)?;
        let mut studio = Self {
            base: base.canonicalize()?,
            _owner: owner,
            unsupported: BTreeMap::new(),
            unavailable: BTreeMap::new(),
        };
        for pid in studio.project_ids()? {
            // Root lock and enumeration errors are global. A single unreadable
            // project must not deny access to the remaining projects or backups.
            match studio.open_project(&pid) {
                Ok(()) => {}
                Err(Error::UnsupportedSchema(version)) => {
                    studio.unsupported.insert(pid, version);
                }
                Err(error) => {
                    let reason = match error {
                        Error::UnsafePath => "프로젝트 경로 또는 식별자를 확인하세요.",
                        Error::StorageFull => "저장 공간을 확보하세요.",
                        Error::Io(_) => "프로젝트 파일과 접근 권한을 확인하세요.",
                        _ => "프로젝트 DB 또는 저장된 작업을 읽을 수 없습니다.",
                    };
                    studio.unavailable.insert(pid, reason);
                }
            }
        }
        Ok(studio)
    }

    pub fn unavailable_projects(&self) -> &BTreeMap<String, &'static str> {
        &self.unavailable
    }

    fn open_project(&self, pid: &str) -> Result<()> {
        let probe = Connection::open_with_flags(
            database_path(&self.folder(pid)?, false)?,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        schema_version(&probe)?;
        if probe.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0))? != "ok"
            || project(&probe)?.id != pid
        {
            return Err(Error::Invalid("프로젝트 DB 내용을 확인하세요."));
        }
        drop(probe);
        let mut conn = self.connection(pid)?;
        let version = schema_version(&conn)?;
        if version < MIGRATIONS.len() {
            // Keep a consistent pre-migration DB including WAL changes. Never
            // replace an earlier snapshot or include it in an asset export.
            let snapshot = tempfile::Builder::new()
                .prefix(&format!("before-v{version}-"))
                .suffix(".sqlite")
                .tempfile_in(self.folder(pid)?)?;
            conn.backup(rusqlite::MAIN_DB, snapshot.path(), None)?;
            snapshot.as_file().sync_all()?;
            snapshot.keep().map_err(|e| e.error)?;
            let tx = conn.transaction_with_behavior(Immediate)?;
            for migration in &MIGRATIONS[version..] {
                tx.execute_batch(migration)?;
            }
            tx.commit()?;
        }
        drop(conn);
        // Validate persisted jobs before handing the project to the queue worker.
        self.snapshot(pid)?;
        self.recover(pid)
    }

    fn project_ids(&self) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(&self.base)? {
            let name = entry?.file_name();
            if let Some(s) = name.to_str().filter(|s| {
                check_id(s).is_ok()
                    && !self.unsupported.contains_key(*s)
                    && !self.unavailable.contains_key(*s)
            }) {
                ids.push(s.to_owned());
            }
        }
        ids.sort_unstable();
        Ok(ids)
    }

    fn folder(&self, pid: &str) -> Result<PathBuf> {
        check_id(pid)?;
        if let Some(&version) = self.unsupported.get(pid) {
            return Err(Error::UnsupportedSchema(version));
        }
        if let Some(reason) = self.unavailable.get(pid) {
            return Err(Error::Invalid(reason));
        }
        dir(self.base.join(pid))
    }

    fn connection(&self, pid: &str) -> Result<Connection> {
        let conn = connect(&self.folder(pid)?, false)?;
        if conn.query_row("SELECT id FROM projects", [], |row| row.get::<_, String>(0))? != pid {
            return Err(Error::UnsafePath);
        }
        Ok(conn)
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut projects = Vec::new();
        for pid in self.project_ids()? {
            projects.push(project(&self.connection(&pid)?)?);
        }
        projects.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(projects)
    }

    pub fn create_project(&self, input: ProjectInput) -> Result<Project> {
        input.validate()?;
        if input.style.style_reference_id.is_some() {
            return Err(Error::Invalid(
                "프로젝트를 만든 후 기준 화풍 이미지를 등록하세요.",
            ));
        }
        let pid = id();
        // Publish the directory only after all files and the initial revision are committed.
        let pending = self.base.join(format!(".new-{pid}"));
        fs::create_dir(&pending)?;
        for sub in SUBDIRS {
            fs::create_dir(pending.join(sub))?;
        }
        let mut conn = connect(&pending, true)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        for migration in MIGRATIONS {
            tx.execute_batch(migration)?;
        }
        tx.execute(
            "INSERT INTO projects(id,active_version) VALUES(?1,1)",
            [&pid],
        )?;
        let project = append_style(&tx, &pid, &input)?;
        tx.commit()?;
        drop(conn);
        fs::rename(pending, self.base.join(pid))?;
        Ok(project)
    }

    pub fn save_project(&self, pid: &str, input: ProjectInput) -> Result<Project> {
        input.validate()?;
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction_with_behavior(Immediate)?;
        // Hold the verified files through the commit for both roles.
        let mut images = Vec::new();
        for image in input.style.confirmed_images(&tx)? {
            let path = self.checked_reference(&tx, pid, &image.id)?;
            images.push(paths::verified_image(&path, &image.sha256)?);
        }
        tx.execute(
            "UPDATE projects SET active_version=active_version+1 WHERE id=?1",
            [pid],
        )?;
        let project = append_style(&tx, pid, &input)?;
        tx.commit()?;
        Ok(project)
    }

    pub fn style_history(&self, pid: &str) -> Result<Vec<Project>> {
        let conn = self.connection(pid)?;
        let mut stmt = conn.prepare("SELECT version,input_json FROM style_revisions WHERE project_id=?1 ORDER BY version DESC")?;
        let mut rows = stmt.query([pid])?;
        let mut history = Vec::new();
        while let Some(row) = rows.next()? {
            history.push(parse_style(
                pid.to_owned(),
                row.get(0)?,
                &row.get::<_, String>(1)?,
            )?);
        }
        Ok(history)
    }

    pub fn project_dir(&self, pid: &str) -> Result<PathBuf> {
        self.connection(pid)?;
        let folder = self.folder(pid)?;
        for sub in SUBDIRS {
            dir(folder.join(sub))?;
        }
        Ok(folder)
    }

    pub fn staging_dir(&self, pid: &str) -> Result<PathBuf> {
        self.connection(pid)?;
        dir(self.folder(pid)?.join("staging"))
    }

    pub fn image_path(&self, pid: &str, jid: &str) -> Result<PathBuf> {
        if self.job(pid, jid)?.mode != "real" {
            return Err(Error::Invalid(
                "시뮬레이션은 이미지 파일을 만들지 않습니다.",
            ));
        }
        self.original_path(pid, jid)
    }

    fn original_path(&self, pid: &str, jid: &str) -> Result<PathBuf> {
        check_id(jid)?;
        let path = dir(self.folder(pid)?.join("originals"))?.join(format!("{jid}.png"));
        file_if_present(&path)?;
        Ok(path)
    }

    pub fn reviews(&self, pid: &str, jid: &str) -> Result<Vec<Review>> {
        let mut conn = self.connection(pid)?;
        let tx = conn.transaction()?;
        trash::ensure_visible(&tx, jid)?;
        let mut stmt = tx.prepare(
            "SELECT r.input_json,r.created_at FROM reviews r
             JOIN assets a ON r.asset_id=a.id WHERE a.job_id=?1 ORDER BY r.rowid DESC",
        )?;
        let mut rows = stmt.query([jid])?;
        let mut reviews = Vec::new();
        while let Some(row) = rows.next()? {
            reviews.push(Review {
                input: serde_json::from_str(&row.get::<_, String>(0)?)?,
                created_at: row.get(1)?,
            });
        }
        Ok(reviews)
    }

    pub fn review_asset(&self, pid: &str, jid: &str, input: ReviewInput) -> Result<Vec<Review>> {
        input.validate()?;
        check_file(&self.image_path(pid, jid)?)?;
        let conn = self.connection(pid)?;
        let changed = conn.execute(
            "INSERT INTO reviews(id,asset_id,input_json,created_at)
             SELECT ?1,a.id,?2,?3 FROM assets a JOIN jobs j ON j.id=a.job_id
             WHERE j.id=?4 AND j.state='succeeded'
               AND NOT EXISTS (SELECT 1 FROM trashed_assets t WHERE t.job_id=j.id)",
            params![id(), serde_json::to_string(&input)?, now(), jid],
        )?;
        if changed != 1 {
            return Err(Error::State);
        }
        self.reviews(pid, jid)
    }

    pub fn list_trends(&self, pid: &str) -> Result<Vec<Trend>> {
        let conn = self.connection(pid)?;
        let mut stmt =
            conn.prepare("SELECT id,input_json,collected_at FROM trends ORDER BY rowid DESC")?;
        let mut rows = stmt.query([])?;
        let mut trends = Vec::new();
        while let Some(row) = rows.next()? {
            trends.push(Trend {
                id: row.get(0)?,
                input: serde_json::from_str(&row.get::<_, String>(1)?)?,
                collected_at: row.get(2)?,
            });
        }
        Ok(trends)
    }

    pub fn add_trend(&self, pid: &str, input: TrendInput) -> Result<Vec<Trend>> {
        input.validate()?;
        self.connection(pid)?.execute(
            "INSERT INTO trends(id,input_json,collected_at) VALUES(?1,?2,?3)",
            params![id(), serde_json::to_string(&input)?, now()],
        )?;
        self.list_trends(pid)
    }
}
