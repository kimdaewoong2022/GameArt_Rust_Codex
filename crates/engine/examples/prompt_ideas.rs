//! Local LM Studio check using a temporary project and original sample briefs.
//! `cargo run --locked -p gameart-engine --example prompt_ideas -- <modelId> [character|background|both] [--count 1..12] [--clear-idle-cache]`
use anyhow::{Context, Result, bail, ensure};
use gameart_engine::{Engine, IdeaRequest};
use gameart_studio::{ProjectInput, Style};
use std::{
    collections::{BTreeMap, HashSet},
    time::Instant,
};

const GENRE: &str = "유리 공예와 재즈가 결합된 추리 리듬 게임";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let model_id = args.next().context("LM Studio 모델 ID를 지정하세요.")?;
    let mut target = None;
    let mut count = None;
    let mut clear_idle_cache = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "character" | "background" | "both" if target.is_none() => target = Some(arg),
            "--clear-idle-cache" if !clear_idle_cache => clear_idle_cache = true,
            "--count" if count.is_none() => {
                count = Some(
                    args.next()
                        .and_then(|s| s.parse::<usize>().ok())
                        .filter(|n| (1..=12).contains(n))
                        .context("--count 다음에 1~12 사이의 정수를 지정하세요.")?,
                );
            }
            _ => bail!("알 수 없거나 중복된 인수입니다. {arg}"),
        }
    }
    let target = target.as_deref().unwrap_or("both");
    let count = count.unwrap_or(2);
    let root = tempfile::tempdir()?;
    let engine = Engine::open(root.path())?;
    let project = engine.studio.create_project(ProjectInput {
        name: "프롬프트 제안 검증".into(),
        genre: GENRE.into(),
        aspect: "16:9".into(),
        style: Style {
            style_reference_id: None,
            secondary_style_reference_id: None,
            palette_strength: 0,
            use_style_swatches: false,
            technique: "Hand-cut paper collage with translucent layers.".into(),
            palette: "청록색과 호박색".into(),
            line: "가는 선".into(),
            detail: "뚜렷한 실루엣".into(),
            lighting: "측광".into(),
            exclusions: "문자, 상표".into(),
        },
    })?;
    for (kind, subject, brief) in [
        (
            "character",
            "role",
            "유리 조각의 공명으로 사라진 연주자를 추적하는 탐정을 제안해 주세요. 후보마다 장비와 외형에 차이를 주세요.",
        ),
        (
            "background",
            "place",
            "사라진 연주자의 즉흥 연주가 유리 벽에 새겨진 장소를 제안해 주세요. 후보마다 이동 동선을 다르게 구성해 주세요.",
        ),
    ] {
        if target != "both" && target != kind {
            continue;
        }
        let request = IdeaRequest {
            model_id: model_id.clone(),
            count,
            clear_idle_cache,
            kind: kind.into(),
            version: project.version,
            project_style: true,
            genre: GENRE.into(),
            brief: brief.into(),
            fixed: BTreeMap::new(),
            avoid: vec![],
        };
        let start = Instant::now();
        let result = engine.prompt_ideas(&project.id, request);
        println!("{kind} · {:.1}s", start.elapsed().as_secs_f32());
        let ideas = result?;
        println!("후보 {}개 · 요청 {count}개", ideas.len());
        ensure!(ideas.len() == count, "{kind} 후보 수가 요청과 다릅니다.");
        let mut titles = HashSet::new();
        for idea in ideas {
            ensure!(
                !idea.title.trim().is_empty(),
                "{kind} 제목이 비어 있습니다."
            );
            ensure!(
                titles.insert(idea.title.trim().to_lowercase()),
                "{kind} 제목이 중복됐습니다."
            );
            ensure!(
                ["style", "lighting", "palette"]
                    .iter()
                    .all(|&key| !idea.fields.contains_key(key)),
                "고정한 스타일이 변경됐습니다."
            );
            println!("{}", idea.title);
            let detail = if kind == "character" {
                "gear"
            } else {
                "landmark"
            };
            for key in ["genre", subject, detail] {
                let field = idea
                    .fields
                    .get(key)
                    .with_context(|| format!("{kind} · {key} 누락"))?;
                ensure!(
                    !field.label.trim().is_empty() && !field.text.trim().is_empty(),
                    "{kind} · {key} 빈 필드"
                );
                println!("  {} · {}", field.label, field.text);
            }
        }
    }
    Ok(())
}
