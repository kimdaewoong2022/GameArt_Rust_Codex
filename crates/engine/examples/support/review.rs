//! Build an offline review page for one isolated automatic QA run, without a GPU.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, path::Path};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    requested: usize,
    completed: usize,
    initial_seed: String,
    projects: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    project: String,
    input: usize,
}

#[derive(Deserialize)]
struct Report {
    project: String,
    #[serde(rename = "storedReferenceSha256")]
    stored_reference_sha256: Option<String>,
    results: Vec<Shot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shot {
    seed: String,
    original: String,
    original_sha256: Option<String>,
    #[serde(rename = "final")]
    selected: String,
    first_check: String,
    quality: String,
    sha256: String,
    view: String,
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn check_png(root: &Path, path: &str, hash: Option<&str>) -> Result<bool> {
    let file = root.join(path);
    ensure!(file.is_file(), "missing PNG {path}");
    if let Some(expected) = hash {
        let digest = Sha256::digest(fs::read(file)?);
        ensure!(format!("{digest:x}") == expected, "PNG mismatch {path}");
    }
    Ok(hash.is_some())
}

fn render(root: &Path, run: Run) -> Result<String> {
    ensure!(run.completed == run.projects.len() && run.completed <= run.requested);
    let seed = run.initial_seed.parse::<u64>()?;
    let mut cards = String::new();
    let mut manual = 0;
    let mut retries = 0;
    let mut unverified = 0;
    for (index, entry) in run.projects.iter().enumerate() {
        ensure!(entry.input == index + 1);
        let id = Uuid::parse_str(&entry.project)?;
        let report: Report = serde_json::from_slice(&fs::read(root.join(format!("{id}.json")))?)?;
        ensure!(report.project == entry.project && report.results.len() == 6);
        let base = format!("projects/{id}");
        let refs =
            fs::read_dir(root.join(&base).join("refs"))?.collect::<std::io::Result<Vec<_>>>()?;
        ensure!(refs.len() == 1, "expected one reference in {id}");
        let name = refs[0]
            .file_name()
            .into_string()
            .ok()
            .context("invalid reference name")?;
        let reference =
            Uuid::parse_str(name.strip_suffix(".png").context("missing reference PNG")?)?;
        let path = format!("{base}/refs/{reference}.png");
        unverified += usize::from(!check_png(
            root,
            &path,
            report.stored_reference_sha256.as_deref(),
        )?);
        let count = report
            .results
            .iter()
            .filter(|s| s.quality.starts_with("수동 검수 필요"))
            .count();
        let class = if count > 0 { "attention" } else { "clear" };
        manual += count;
        write!(
            cards,
            r#"<section class="{class}"><h2>캐릭터 {:02} <a href="{id}.json">검사 기록</a></h2><div class="grid"><figure><a href="{path}"><img loading="lazy" alt="기준본" src="{path}"></a><figcaption>기준본</figcaption></figure>"#,
            entry.input
        )?;
        for (key, title) in [
            ("front view", "정면"),
            ("profile", "측면"),
            ("rear view", "후면"),
            ("smile", "미소"),
            ("surprised", "놀람"),
            ("frown", "찡그림"),
        ] {
            let shot = report
                .results
                .iter()
                .find(|s| s.view.contains(key))
                .with_context(|| format!("missing view {key} in {id}"))?;
            let selected = Uuid::parse_str(&shot.selected)?;
            let original = Uuid::parse_str(&shot.original)?;
            let path = format!("{base}/originals/{selected}.png");
            check_png(root, &path, Some(&shot.sha256))?;
            let status = if shot.quality == "기초 검사 통과" {
                "pass"
            } else {
                ensure!(shot.quality.starts_with("수동 검수 필요"));
                "warn"
            };
            write!(
                cards,
                r#"<figure><a href="{path}"><img loading="lazy" src="{path}" alt="{title}" title="{}"></a><figcaption>{title}<small class="{status}">{}</small>"#,
                escape(&shot.view),
                escape(&shot.quality)
            )?;
            if original != selected {
                retries += 1;
                let retry_seed = shot.seed.parse::<u64>()?;
                write!(cards, "<small>재생성 시드 {retry_seed}</small>")?;
                let path = format!("{base}/originals/{original}.png");
                unverified +=
                    usize::from(!check_png(root, &path, shot.original_sha256.as_deref())?);
                write!(
                    cards,
                    r#"<details><summary>재생성 전 보기</summary><small>{}</small><a href="{path}"><img loading="lazy" src="{path}" alt="재생성 전 {title}"></a></details>"#,
                    escape(&shot.first_check)
                )?;
            }
            cards.push_str("</figcaption></figure>");
        }
        cards.push_str("</div></section>");
    }
    let notice = if unverified == 0 {
        String::new()
    } else {
        format!(
            r#"<p class="warn">이전 기록에서 저장된 기준본 또는 재생성 전 이미지 {unverified}장의 해시를 확인할 수 없습니다.</p>"#
        )
    };
    Ok(format!(
        r#"<!doctype html><html lang="ko"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src 'self' file:; style-src 'unsafe-inline'">
<title>GameArt 캐릭터 검수</title><style>{}</style>
<main><header><h1>캐릭터 검수</h1><p>시드 {seed} · 기준본 {} / {} · 기초 검사 통과 {}장 · 수동 검수 {manual}장 · 재생성 {retries}회</p>
<p>이미지를 누르면 원본 크기로 열립니다. 기초 검사와 별도로 의상과 장비의 세부 형태를 확인하세요.</p>{notice}</header>
<input id="filter" type="checkbox"><label for="filter">수동 검수가 필요한 캐릭터만 표시</label>
<p class="empty">수동 검수로 분류된 캐릭터가 없습니다.</p>
{cards}</main></html>"#,
        include_str!("review.css"),
        run.completed,
        run.requested,
        run.completed * 6 - manual
    ))
}

pub fn write_page(root: &Path) -> Result<()> {
    let page = render(
        root,
        serde_json::from_slice(&fs::read(root.join("summary.json"))?)?,
    )?;
    let path = root.join("review.html");
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    std::io::Write::write_all(&mut temp, page.as_bytes())?;
    temp.persist(&path)?;
    println!("{}", path.display());
    Ok(())
}

#[test]
fn page_orders_views_escapes_notes_and_rejects_changed_results() -> Result<()> {
    use serde_json::json;
    let root = tempfile::tempdir()?;
    let id = Uuid::new_v4();
    let project = root.path().join("projects").join(id.to_string());
    let originals = project.join("originals");
    fs::create_dir_all(&originals)?;
    fs::create_dir_all(project.join("refs"))?;
    let reference = project.join("refs").join(format!("{}.png", Uuid::new_v4()));
    fs::write(&reference, b"reference")?;
    let mut shots = Vec::new();
    for view in [
        "profile",
        "smile",
        "surprised",
        "frown",
        "rear view",
        "front view",
    ] {
        let selected = Uuid::new_v4();
        let original = if view == "profile" {
            Uuid::new_v4()
        } else {
            selected
        };
        fs::write(originals.join(format!("{original}.png")), b"before")?;
        fs::write(originals.join(format!("{selected}.png")), view.as_bytes())?;
        shots.push(json!({
            "originalSha256":format!("{:x}",Sha256::digest(b"before")),
            "seed":if view=="profile" {"1".into()}else{u64::MAX.to_string()},
            "view":view,"original":original.to_string(),"final":selected.to_string(),
            "sha256":format!("{:x}",Sha256::digest(view.as_bytes())),
            "firstCheck":"<bad>","quality":if view=="profile" {"수동 검수 필요 · <script>"}else{"기초 검사 통과"}
        }));
    }
    fs::write(
        root.path().join(format!("{id}.json")),
        serde_json::to_vec(&json!({"project":id.to_string(),"results":shots}))?,
    )?;
    let run = || Run {
        requested: 2,
        completed: 1,
        initial_seed: u64::MAX.to_string(),
        projects: vec![Entry {
            input: 1,
            project: id.to_string(),
        }],
    };
    let page = render(root.path(), run())?;
    assert_eq!(page.matches("재생성 시드 1</small>").count(), 1);
    assert!(page.contains("기준본 1 / 2 · 기초 검사 통과 5장 · 수동 검수 1장 · 재생성 1회"));
    assert!(page.find("정면").unwrap() < page.find("측면").unwrap());
    assert!(page.contains("&lt;script&gt;") && page.contains("&lt;bad&gt;"));
    assert_eq!(page.matches("<img ").count(), 8);
    assert!(page.contains("이미지 1장의 해시"));
    let report = json!({"project":id.to_string(),"results":shots,
        "storedReferenceSha256":format!("{:x}",Sha256::digest(b"reference"))});
    fs::write(
        root.path().join(format!("{id}.json")),
        serde_json::to_vec(&report)?,
    )?;
    assert!(!render(root.path(), run())?.contains("이전 기록"));
    fs::write(&reference, b"changed")?;
    assert!(
        render(root.path(), run())
            .unwrap_err()
            .to_string()
            .contains("PNG mismatch")
    );
    fs::write(&reference, b"reference")?;
    let before = originals.join(format!("{}.png", shots[0]["original"].as_str().unwrap()));
    fs::write(&before, b"changed")?;
    assert!(
        render(root.path(), run())
            .unwrap_err()
            .to_string()
            .contains("PNG mismatch")
    );
    fs::write(&before, b"before")?;
    let changed = shots[0]["final"].as_str().unwrap();
    fs::write(originals.join(format!("{changed}.png")), b"changed")?;
    assert!(
        render(root.path(), run())
            .unwrap_err()
            .to_string()
            .contains("PNG mismatch")
    );
    Ok(())
}
