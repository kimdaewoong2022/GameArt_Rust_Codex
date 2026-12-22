use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{Error, MAX_REFERENCE_PNG, Result};

pub(super) fn id() -> String {
    Uuid::new_v4().to_string()
}

pub(super) fn check_id(value: &str) -> Result<()> {
    if !Uuid::parse_str(value).is_ok_and(|v| v.to_string() == value) {
        return Err(Error::Invalid("잘못된 식별자입니다."));
    }
    Ok(())
}

// On Windows a junction or mount point may be a reparse point without being a symlink.
fn check_entry(path: &Path, directory: bool) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x0400;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err(Error::UnsafePath);
        }
    }
    if metadata.is_symlink()
        || (directory && !metadata.is_dir())
        || (!directory && !metadata.is_file())
    {
        return Err(Error::UnsafePath);
    }
    Ok(())
}

pub(super) fn check_file(path: &Path) -> Result<()> {
    check_entry(path, false)
}

pub(super) fn verified_image(path: &Path, sha: &str) -> Result<File> {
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
            "HASH_MISMATCH · 원본 또는 참조 이미지 사본이 변경되었습니다.",
        ));
    }
    Ok(file)
}

pub(super) fn file_if_present(path: &Path) -> Result<()> {
    match check_file(path) {
        Err(Error::Io(e)) if e.kind() == ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

pub(super) fn dir(path: PathBuf) -> Result<PathBuf> {
    check_entry(&path, true)?;
    Ok(path)
}

pub(super) fn lock_root(root: &Path) -> Result<File> {
    fs::create_dir_all(root)?;
    check_entry(root, true)?;
    let path = root.join("studio.lock");
    file_if_present(&path)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock().map_err(|_| Error::Locked)?;
    Ok(file)
}
