use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(crate) struct Weight {
    pub name: &'static str,
    subdir: &'static str,
    filename: &'static str,
    bytes: u64,
    pub sha: &'static str,
}
pub(crate) const WEIGHTS: [Weight; 3] = [
    Weight {
        name: "FLUX.2 Klein 4B",
        subdir: "diffusion_models",
        filename: "flux-2-klein-4b.safetensors",
        bytes: 7_751_105_712,
        sha: "ec3d4e733a771f61c052fb4856c48b336c55eaf2c65487c2a1faeb9bbda7a343",
    },
    Weight {
        name: "Qwen 3 4B 인코더",
        subdir: "text_encoders",
        filename: "qwen_3_4b.safetensors",
        bytes: 8_044_982_048,
        sha: "6c671498573ac2f7a5501502ccce8d2b08ea6ca2f661c458e708f36b36edfc5a",
    },
    Weight {
        name: "FLUX.2 VAE",
        subdir: "vae",
        filename: "flux2-vae.safetensors",
        bytes: 336_211_292,
        sha: "868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3",
    },
];

pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Signature {
    pub path: PathBuf,
    len: u64,
    modified: SystemTime,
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
        matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))),
        "네트워크 경로를 사용할 수 없습니다."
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
            let partial = ["part", "tmp", "crdownload", "download"]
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
            let header = String::from_utf8_lossy(&buffer[..n.min(256)]).to_ascii_lowercase();
            ensure!(
                !header.trim_start().starts_with("<html")
                    && !header.trim_start().starts_with("<!doctype"),
                "HTML_RESPONSE · 모델 대신 웹 페이지가 저장되었습니다."
            );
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
pub(crate) fn default_dir() -> PathBuf {
    let roots = roots();
    let presets = [".runtime/ComfyUI/models", "ComfyUI/models", "models"];
    roots
        .iter()
        .flat_map(|r| presets.map(|s| r.join(s)))
        .find(|p| local_path(p).is_ok() && p.is_dir())
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("ComfyUI/models"))
}

impl Weight {
    pub fn check(&self, dir: &Path, cache: Option<&Signature>) -> Result<Signature> {
        let installed = dir.join(self.subdir).join(self.filename);
        // Also report a downloaded backbone before ComfyUI is installed.
        // When registered, verify the copy that the server will actually use.
        let mut path = installed.clone();
        if self.filename == WEIGHTS[0].filename {
            let download = dirs::download_dir()
                .into_iter()
                .chain(roots())
                .map(|r| r.join(self.filename))
                .find(|p| local_path(p).is_ok() && p.is_file());
            if local_path(&installed).is_ok()
                && !installed.try_exists()?
                && let Some(p) = download
            {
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
