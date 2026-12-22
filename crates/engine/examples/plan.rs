//! Local LM Studio integration check. No client artwork or other project data.
use anyhow::{Context, Result, ensure};
use gameart_engine::{Brief, Engine};
use serde_json::json;

fn main() -> Result<()> {
    let model_id = std::env::args()
        .nth(1)
        .context("LM Studio 모델 ID를 지정하세요.")?;
    let root = tempfile::tempdir()?;
    let engine = Engine::open(root.path())?;
    let project=engine.studio.create_project(serde_json::from_value(json!({
        "name":"기획 검증","genre":"어드벤처","aspect":"16:9",
        "style":{"palette":"청록","line":"잉크","detail":"중","lighting":"석양","exclusions":"문자, 상표"}
    }))?)?;
    let trend=engine.studio.add_trend(&project.id,serde_json::from_value(json!({
        "url":"https://example.org/paper","summary":"시험용 종이 질감","features":"visible paper fibers",
        "publishedAt":null,"usage":"질감 기획","evidence":"자체 시험용 문구"
    }))?)?.remove(0);
    let mut valid = false;
    for change in [
        "표정만 미소로 바꾸고 지정한 종이 섬유 질감을 표현해 주세요.",
        "머리카락 색상을 붉게 바꿔 주세요.",
    ] {
        let plan=engine.plan_prompt(&project.id, Brief{
            version: Some(project.version), project_style: true,
            model_id:model_id.clone(),brief:"해안 마을의 성인 등대지기 초상화를 기획해 주세요. 얼굴, 코트, 랜턴과 섬유 질감을 묘사하세요.".into(),
            locked:"은색 짧은 머리를 유지하고 이끼색 코트와 황동 랜턴을 그대로 두세요.".into(),
            changes:change.into(),trend_ids:vec![trend.id.clone()]
        })?;
        println!("{}", serde_json::to_string(&plan)?);
        if !valid {
            let en = plan.prompt_en.to_lowercase();
            ensure!(
                plan.conflicts.is_empty()
                    && en.contains("lantern")
                    && en.contains("silver")
                    && en.contains("smil")
                    && en.contains("paper")
                    && plan.trend_ids.contains(&trend.id),
                "영문 기획 또는 자료 검증 실패"
            );
            valid = true;
        } else {
            ensure!(
                !plan.conflicts.is_empty(),
                "의미상 잠금 충돌을 감지하지 못했습니다."
            );
        }
    }
    Ok(())
}
