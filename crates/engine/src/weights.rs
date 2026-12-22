use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Weight {
    pub name: &'static str,
    subdir: &'static str,
    filename: &'static str,
    bytes: u64,
    #[serde(rename = "sha256")]
    pub sha: &'static str,
    pub url: &'static str,
}

// The UI and the manual registration script use this same versioned list.
pub(crate) static WEIGHTS: LazyLock<[Weight; 3]> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../scripts/models.json"))
        .expect("invalid model manifest")
});

pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Signature {
    pub path: PathBuf,
    len: u64,
    modified: SystemTime,
}

#[cfg(windows)]
fn is_local_drive(path: &Path, drive_type: impl FnOnce(&[u16]) -> u32) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::System::WindowsProgramming::{
        DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE,
    };
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    matches!(
        drive_type(&drive),
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    )
}

pub(crate) fn local_path(path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && !path
                .components()
                .any(|c| c == std::path::Component::ParentDir),
        "절대 로컬 경로를 지정하세요."
    );
    #[cfg(windows)]
    ensure!(
        is_local_drive(path, |drive| {
            // SAFETY: is_local_drive passes a live, NUL-terminated UTF-16 drive root.
            unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) }
        }),
        "로컬 드라이브를 확인하세요. 네트워크 드라이브는 사용할 수 없습니다."
    );
    for parent in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = match fs::symlink_metadata(parent) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(e.into()),
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes() & 0x400 == 0,
                "재분석 지점을 사용할 수 없습니다."
            );
        }
        ensure!(!meta.is_symlink(), "심볼릭 링크를 사용할 수 없습니다.");
    }
    Ok(())
}

fn signature(path: &Path, expected: &Weight) -> Result<Signature> {
    local_path(path)?;
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let partial = ["part", "partial", "tmp", "crdownload", "download"]
                .iter()
                .any(|ext| path.with_extension(format!("safetensors.{ext}")).exists());
            if partial {
                bail!("PARTIAL_FILE · 미완성 파일입니다. 다운로드를 완료하세요.")
            }
            bail!("MODEL_MISSING · 공식 파일을 이 위치에 등록하세요.")
        }
        Err(e) => return Err(e.into()),
    };
    ensure!(meta.is_file(), "일반 파일이 아닙니다.");
    if meta.len() != expected.bytes {
        let mut header = [0; 256];
        let count = File::open(path)?.read(&mut header)?;
        check_header(&header[..count])?;
    }
    ensure!(
        meta.len() == expected.bytes,
        "SIZE_MISMATCH · {} / {} 바이트. 원본을 확인하세요.",
        meta.len(),
        expected.bytes
    );
    Ok(Signature {
        path: path.to_owned(),
        len: meta.len(),
        modified: meta.modified()?,
    })
}

impl Signature {
    pub fn unchanged(&self, expected: &Weight) -> bool {
        signature(&self.path, expected)
            .as_ref()
            .is_ok_and(|s| s == self)
    }
}

fn check_header(bytes: &[u8]) -> Result<()> {
    let text = String::from_utf8_lossy(bytes)
        .trim_start()
        .to_ascii_lowercase();
    ensure!(
        !text.starts_with("<html") && !text.starts_with("<!doctype"),
        "HTML_RESPONSE · 웹 페이지가 저장되었습니다. 모델 파일을 직접 받으세요."
    );
    ensure!(
        !text.starts_with("version https://git-lfs.github.com/spec/"),
        "MODEL_POINTER · 포인터 파일입니다. 원 배포처의 다운로드 링크를 사용하세요."
    );
    Ok(())
}

fn verify(path: &Path, w: &Weight, cache: Option<&Signature>) -> Result<Signature> {
    let sig = signature(path, w)?;
    if cache == Some(&sig) {
        return Ok(sig);
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 4 * 1024 * 1024];
    let mut first = true;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        if first {
            first = false;
            check_header(&buffer[..n.min(256)])?;
        }
        hasher.update(&buffer[..n]);
    }
    ensure!(sig.unchanged(w), "검사 중 파일이 변경되었습니다.");
    ensure!(
        format!("{:x}", hasher.finalize()) == w.sha,
        "HASH_MISMATCH · SHA-256이 다릅니다. 원본을 확인하세요."
    );
    Ok(sig)
}

fn roots() -> Vec<PathBuf> {
    [std::env::current_exe().ok(), std::env::current_dir().ok()]
        .into_iter()
        .flatten()
        .flat_map(|p| {
            p.ancestors()
                .take(6)
                .map(Path::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}
fn find_models(roots: &[PathBuf]) -> Option<PathBuf> {
    let presets = [".runtime/ComfyUI/models", "ComfyUI/models", "models"];
    presets
        .iter()
        .flat_map(|s| roots.iter().map(move |r| r.join(s)))
        .find(|p| local_path(p).is_ok() && p.is_dir())
}

pub(crate) fn default_dir() -> PathBuf {
    find_models(&roots())
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("ComfyUI/models"))
}

impl Weight {
    pub fn check(
        &self,
        dir: &Path,
        cache: Option<&Signature>,
        discover: bool,
    ) -> Result<Signature> {
        let installed = dir.join(self.subdir).join(self.filename);
        // Also report a downloaded backbone before ComfyUI is installed.
        // When registered, verify the copy that the server will actually use.
        let mut path = installed.clone();
        if discover
            && self.filename == WEIGHTS[0].filename
            && local_path(&installed).is_ok()
            && !installed.try_exists()?
        {
            let download = dirs::download_dir()
                .into_iter()
                .chain(roots())
                .map(|r| r.join(self.filename))
                .find(|p| local_path(p).is_ok() && p.is_file());
            if let Some(p) = download {
                path = p;
            }
        }
        verify(&path, self, cache).with_context(|| path.display().to_string())
    }
    pub fn installed(&self, dir: &Path, s: &Signature) -> bool {
        s.path == dir.join(self.subdir).join(self.filename)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn rejects_mapped_or_unavailable_drives_before_filesystem_access() {
        use windows_sys::Win32::System::WindowsProgramming::*;
        for kind in [DRIVE_UNKNOWN, DRIVE_NO_ROOT_DIR, DRIVE_REMOTE] {
            assert!(!is_local_drive(Path::new(r"Z:\models"), |_| kind));
        }
        assert!(is_local_drive(Path::new(r"\\?\C:\models"), |root| {
            assert_eq!(root, [67, 58, 92, 0]);
            DRIVE_FIXED
        }));
        assert!(!is_local_drive(
            Path::new(r"\\server\share\models"),
            |_| panic!()
        ));
    }

    #[test]
    fn dedicated_models_take_priority_over_a_generic_build_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let build = tmp.path().join("target");
        let runtime = tmp.path().join(".runtime/ComfyUI/models");
        fs::create_dir_all(build.join("models")).unwrap();
        fs::create_dir_all(&runtime).unwrap();
        assert_eq!(find_models(&[build, tmp.path().to_owned()]), Some(runtime));
    }
    #[test]
    fn manual_manifest_matches_workflows_and_downloads() {
        let required = [
            ("diffusion_models", "flux-2-klein-4b.safetensors"),
            ("text_encoders", "qwen_3_4b.safetensors"),
            ("vae", "flux2-vae.safetensors"),
        ];
        for (w, (subdir, filename)) in WEIGHTS.iter().zip(required) {
            assert_eq!((w.subdir, w.filename), (subdir, filename));
            assert!(
                w.bytes > 0 && w.sha.len() == 64 && w.sha.bytes().all(|b| b.is_ascii_hexdigit())
            );
            let (_, suffix) = w.url.split_once("/resolve/").unwrap();
            let (revision, _) = suffix.split_once('/').unwrap();
            assert!(revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(w.url.starts_with("https://huggingface.co/") && w.url.ends_with(filename));
            for graph in [
                include_str!("../../../workflows/text_v1.json"),
                include_str!("../../../workflows/edit_v1.json"),
            ] {
                assert!(graph.contains(filename));
            }
        }
    }

    #[test]
    fn explicit_model_dir_does_not_fall_back_to_downloads() {
        let d = tempfile::tempdir().unwrap();
        let err = WEIGHTS[0].check(d.path(), None, false).unwrap_err();
        assert!(format!("{err:#}").contains("MODEL_MISSING"));
    }

    #[test]
    fn distinguishes_partial_html_size_and_digest() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("m.safetensors");
        let mut w = Weight {
            bytes: 6,
            sha: "",
            ..WEIGHTS[0]
        };
        let reason = |w: &Weight| verify(&p, w, None).unwrap_err().to_string();
        assert!(reason(&w).contains("MODEL_MISSING"));
        fs::write(p.with_extension("safetensors.part"), b"x").unwrap();
        assert!(reason(&w).contains("PARTIAL_FILE"));
        fs::write(&p, b"x").unwrap();
        assert!(reason(&w).contains("SIZE_MISMATCH"));
        fs::write(&p, b"version https://git-lfs.github.com/spec/v1").unwrap();
        assert!(reason(&w).contains("MODEL_POINTER"));
        fs::write(&p, b"<!doctype html><body>not a model").unwrap();
        assert!(reason(&w).contains("HTML_RESPONSE"));
        fs::write(&p, b"<HTML>").unwrap();
        assert!(reason(&w).contains("HTML_RESPONSE"));
        fs::write(&p, b"abcdef").unwrap();
        assert!(reason(&w).contains("HASH_MISMATCH"));
        w.sha = "bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721";
        let sig = verify(&p, &w, None).unwrap();
        fs::write(&p, b"changed").unwrap();
        assert!(!sig.unchanged(&w));
    }
}
