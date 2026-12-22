//! Optional local QA. Always use the public README example and a separate workspace.
use super::*;
use crate::{automatic, graph_hash_for_job};

fn guard(engine: &Engine, pid: &str) -> Result<String> {
    // The README strip has four equal cells. Its first cell is the front reference.
    let strip = image::load_from_memory(include_bytes!(
        "../../../../docs/images/shield-guard-views.jpg"
    ))?;
    let front = strip.crop_imm(0, 0, strip.width() / 4, strip.height());
    let mut png = Cursor::new(Vec::new());
    front
        .resize_exact(624, 912, image::imageops::FilterType::Lanczos3)
        .write_to(&mut png, image::ImageFormat::Png)?;
    Ok(import_reference(
        &engine.studio,
        pid,
        "guard.png",
        &STANDARD.encode(png.into_inner()),
        true,
    )?
    .id)
}

#[test]
fn preview_low_memory_strip_without_a_server() -> Result<()> {
    let root = tempfile::tempdir()?;
    let engine = Engine::open(root.path())?;
    let pid = trial_project(&engine)?;
    let rid = guard(&engine, &pid)?;
    let batches = automatic::plan_with_memory(&engine.studio, &pid, &rid, 1, 92741, true)?;
    engine.studio.enqueue_character_set(&pid, batches)?;
    let jobs = engine.studio.snapshot(&pid)?.jobs;
    assert_eq!(jobs.len(), 6);
    assert!(
        jobs.iter()
            .all(|job| job.low_memory && job.reference_id.as_deref() == Some(&rid))
    );
    assert_eq!(
        jobs.iter()
            .filter(|job| (job.width, job.height) == (624, 912))
            .count(),
        3
    );
    assert_eq!(
        jobs.iter()
            .filter(|job| (job.width, job.height) == (768, 768) && job.face_mask.is_some())
            .count(),
        3
    );
    for job in &jobs {
        crate::graph::validate_transform(job, 624, 912)?;
        let mut standard = job.clone();
        standard.low_memory = false;
        assert_ne!(graph_hash_for_job(&standard), graph_hash_for_job(job));
    }
    Ok(())
}

#[test]
#[ignore = "opt-in: up to eight real ComfyUI jobs, no automatic retries"]
fn local_low_memory_suite() -> Result<()> {
    ensure!(
        std::env::var("GAMEART_LOW_MEMORY_TRIALS").as_deref() == Ok("1"),
        "set GAMEART_LOW_MEMORY_TRIALS=1 to submit"
    );
    let root = tempfile::tempdir()?;
    let engine = Engine::open(root.path())?;
    let mut settings = engine.settings();
    settings.low_memory = true;
    let pid = trial_project(&engine)?;
    let rid = guard(&engine, &pid)?;
    let mut report = engine.diagnose(settings)?;
    ensure!(
        report.ready && report.low_memory_edit_ready,
        "저메모리 문구 생성·참조 편집 환경 점검 필요"
    );
    let server = report.server.as_ref().context("서버 없음")?;
    println!(
        "ComfyUI {} · {:?} · {} · {:?}",
        server.version,
        server.pytorch_version,
        server.devices.first().context("주 장치 없음")?.name,
        server.memory_flags
    );
    // One-based start lets a tester skip previously completed submissions.
    let start = std::env::var("GAMEART_LOW_MEMORY_START")
        .unwrap_or_else(|_| "1".into())
        .parse::<usize>()?;
    ensure!((1..=8).contains(&start), "시작 번호는 1~8입니다.");
    println!("시험 대상 작업 {start}~8");
    for (width, height, edit) in [(624, 912, false), (768, 512, true)]
        .into_iter()
        .skip(start - 1)
    {
        report = engine.generation_trial(&report.fingerprint, width, height, edit)?;
        let record = &report.trials[0];
        println!(
            "{width}×{height} edit={edit} {} ms · {}",
            record.elapsed_ms, record.detail
        );
        ensure!(
            record.low_memory && record.success && record.fingerprint == report.fingerprint,
            "시험 생성 또는 환경 일치 확인 실패"
        );
    }
    engine.enqueue_character_set(&pid, &rid, 1, 92741)?;
    let original = engine.studio.snapshot(&pid)?.jobs;
    ensure!(
        original.len() == 6 && original.iter().all(|j| j.low_memory),
        "자동 구성 오류"
    );
    let client = crate::comfy::Local::new(report.settings.comfy_port)?;
    let mut passed = 0;
    for (index, expected) in original.iter().enumerate() {
        if index + 3 < start {
            engine.studio.cancel_job(&pid, &expected.id)?;
            continue;
        }
        let queue = client.read("/prompt")?;
        ensure!(
            queue["exec_info"]["queue_remaining"].as_u64() == Some(0),
            "ComfyUI가 사용 중입니다."
        );
        ensure!(
            engine.tick_trial(&pid, &expected.id)?,
            "작업을 시작할 수 없습니다."
        );
        let job = engine
            .studio
            .pending_check(&pid)?
            .context("검사 대기 결과 없음")?;
        ensure!(
            job.id == expected.id && job.attempt == 1,
            "작업 순서 확인 필요"
        );
        let output = job.output.as_ref().context("출력 누락")?;
        ensure!(
            output.graph_hash == graph_hash_for_job(expected),
            "작업 그래프 불일치"
        );
        let result = automatic::assess(&engine.studio, &pid, &job)?;
        // Flag a missed check for manual review in this temporary DB. Never enqueue retries.
        let verdict = if result.is_none() {
            passed += 1;
            Ok(None)
        } else {
            Err(())
        };
        engine.studio.record_check(&pid, &job.id, verdict)?;
        println!(
            "{} · {}×{} · {} ms · {} · {}",
            index + 1,
            job.width,
            job.height,
            output.elapsed_ms,
            result.unwrap_or("기초 검사 통과"),
            job.id
        );
    }
    ensure!(
        engine.studio.snapshot(&pid)?.jobs.len() == 6,
        "추가 생성 작업 감지"
    );
    println!("기초 검사 통과 {passed}/{} · 재생성 0건", 6.min(9 - start));
    Ok(())
}
