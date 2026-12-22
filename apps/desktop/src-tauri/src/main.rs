#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gameart_engine::{
    Brief, Delivery, Diagnosis, Engine, IdeaRequest, Plan, PromptIdea, Proof, Settings,
};
use gameart_studio::{
    Backup, Batch, Combo, Project, ProjectInput, Reference, Review, ReviewInput, Rights,
    RightsInput, Snapshot, Trend, TrendInput,
};
use std::{sync::Arc, thread, time::Duration};
use tauri::{Manager, State};

type App<'a> = State<'a, Arc<Engine>>;
type Reply<T> = Result<T, String>;

async fn blocking<T: Send + 'static>(
    state: App<'_>,
    op: impl FnOnce(&Engine) -> anyhow::Result<T> + Send + 'static,
) -> Reply<T> {
    let app = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || op(&app).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|_| "백그라운드 처리에 실패했습니다.".to_string())?
}

#[tauri::command]
fn settings(state: App<'_>) -> Settings {
    state.settings()
}

#[tauri::command]
async fn diagnose(
    state: App<'_>,
    settings: Settings,
    save_defaults: Option<bool>,
) -> Reply<Diagnosis> {
    blocking(state, move |e| {
        e.inspect_settings(settings, save_defaults.unwrap_or(false))
    })
    .await
}
#[tauri::command]
async fn generation_trial(
    state: App<'_>,
    fingerprint: String,
    width: u32,
    height: u32,
    edit: bool,
) -> Reply<Diagnosis> {
    blocking(state, move |e| {
        e.generation_trial(&fingerprint, width, height, edit)
    })
    .await
}
#[tauri::command]
async fn projects(state: App<'_>) -> Reply<Vec<Project>> {
    blocking(state, |e| Ok(e.studio.projects()?)).await
}
#[tauri::command]
async fn create_project(state: App<'_>, input: ProjectInput) -> Reply<Project> {
    blocking(state, move |e| Ok(e.studio.create_project(input)?)).await
}
#[tauri::command]
async fn save_project(state: App<'_>, project_id: String, input: ProjectInput) -> Reply<Project> {
    blocking(state, move |e| {
        Ok(e.studio.save_project(&project_id, input)?)
    })
    .await
}
#[tauri::command]
async fn snapshot(state: App<'_>, project_id: String) -> Reply<Snapshot> {
    blocking(state, move |e| Ok(e.studio.snapshot(&project_id)?)).await
}
#[tauri::command]
async fn preview_batch(state: App<'_>, project_id: String, batch: Batch) -> Reply<Vec<Combo>> {
    blocking(state, move |e| {
        Ok(e.studio.preview_batch(&project_id, &batch)?)
    })
    .await
}
#[tauri::command]
async fn references(state: App<'_>, project_id: String) -> Reply<Vec<Reference>> {
    blocking(state, move |e| Ok(e.studio.references(&project_id)?)).await
}
#[tauri::command]
async fn import_reference(
    state: App<'_>,
    project_id: String,
    name: String,
    base64: String,
    rights_confirmed: bool,
) -> Reply<Reference> {
    blocking(state, move |e| {
        gameart_engine::import_reference(&e.studio, &project_id, &name, &base64, rights_confirmed)
    })
    .await
}
#[tauri::command]
async fn reference_image(
    state: App<'_>,
    project_id: String,
    reference_id: String,
) -> Reply<String> {
    blocking(state, move |e| {
        gameart_engine::reference_image(&e.studio, &project_id, &reference_id)
    })
    .await
}
#[tauri::command]
async fn automatic_character(
    state: App<'_>,
    project_id: String,
    reference_id: String,
    version: u32,
    seed: String,
    low_memory: Option<bool>,
) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.enqueue_character_set_with_memory(
            &project_id,
            &reference_id,
            version,
            seed.parse()?,
            low_memory.unwrap_or_else(|| e.settings().low_memory),
        )?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn enqueue_batch(state: App<'_>, project_id: String, batch: Batch) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.enqueue(&project_id, batch)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn pause_queue(state: App<'_>, project_id: String, paused: bool) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.studio.pause_queue(&project_id, paused)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn cancel_job(state: App<'_>, project_id: String, job_id: String) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.studio.cancel_job(&project_id, &job_id)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn retry_job(state: App<'_>, project_id: String, job_id: String) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.studio.retry_job(&project_id, &job_id)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn trash_asset(state: App<'_>, project_id: String, job_id: String) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.studio.trash_asset(&project_id, &job_id)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn restore_asset(state: App<'_>, project_id: String, job_id: String) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.studio.restore_asset(&project_id, &job_id)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn image_data(state: App<'_>, project_id: String, job_id: String) -> Reply<String> {
    blocking(state, move |e| {
        gameart_engine::image_data(&e.studio, &project_id, &job_id)
    })
    .await
}
#[tauri::command]
async fn reviews(state: App<'_>, project_id: String, job_id: String) -> Reply<Vec<Review>> {
    blocking(state, move |e| {
        Ok(e.studio.reviews(&project_id, &job_id)?)
    })
    .await
}
#[tauri::command]
async fn review_asset(
    state: App<'_>,
    project_id: String,
    job_id: String,
    input: ReviewInput,
) -> Reply<Vec<Review>> {
    blocking(state, move |e| {
        Ok(e.studio.review_asset(&project_id, &job_id, input)?)
    })
    .await
}
#[tauri::command]
async fn export_png(
    state: App<'_>,
    project_id: String,
    job_id: String,
    name: String,
    actor: String,
    evidence: String,
    rights_confirmed: bool,
) -> Reply<String> {
    blocking(state, move |e| {
        let proof = Proof {
            actor: &actor,
            evidence: &evidence,
            rights_confirmed,
        };
        Ok(
            gameart_engine::export_png(&e.studio, &project_id, &job_id, &name, proof)?
                .display()
                .to_string(),
        )
    })
    .await
}
#[tauri::command]
async fn list_trends(state: App<'_>, project_id: String) -> Reply<Vec<Trend>> {
    blocking(state, move |e| Ok(e.studio.list_trends(&project_id)?)).await
}
#[tauri::command]
async fn add_trend(state: App<'_>, project_id: String, input: TrendInput) -> Reply<Vec<Trend>> {
    blocking(state, move |e| {
        Ok(e.studio.add_trend(&project_id, input)?)
    })
    .await
}
#[tauri::command]
async fn lm_models(state: App<'_>, ideas: Option<bool>) -> Reply<Vec<String>> {
    blocking(state, move |engine| {
        if ideas == Some(true) {
            engine.idea_models()
        } else {
            engine.lm_models()
        }
    })
    .await
}
#[tauri::command]
async fn prompt_ideas(
    state: App<'_>,
    project_id: String,
    input: IdeaRequest,
    on_batch: tauri::ipc::Channel<Vec<PromptIdea>>,
) -> Reply<Vec<PromptIdea>> {
    blocking(state, move |e| {
        e.prompt_ideas_with_progress(&project_id, input, |batch| {
            let _ = on_batch.send(batch.to_vec());
        })
    })
    .await
}
#[tauri::command]
async fn plan_prompt(state: App<'_>, project_id: String, input: Brief) -> Reply<Plan> {
    blocking(state, move |e| e.plan_prompt(&project_id, input)).await
}

#[tauri::command]
async fn style_history(state: App<'_>, project_id: String) -> Reply<Vec<Project>> {
    blocking(state, move |e| Ok(e.studio.style_history(&project_id)?)).await
}
#[tauri::command]
async fn derive_reference(state: App<'_>, project_id: String, job_id: String) -> Reply<Reference> {
    blocking(state, move |e| {
        Ok(e.studio.derive_reference(&project_id, &job_id)?)
    })
    .await
}
#[tauri::command]
async fn derive_style_reference(
    state: App<'_>,
    project_id: String,
    job_id: String,
) -> Reply<Reference> {
    blocking(state, move |e| {
        Ok(e.studio.derive_style_reference(&project_id, &job_id)?)
    })
    .await
}
#[tauri::command]
async fn derive_expression_reference(
    state: App<'_>,
    project_id: String,
    job_id: String,
) -> Reply<Reference> {
    blocking(state, move |e| {
        Ok(e.studio.derive_expression_reference(&project_id, &job_id)?)
    })
    .await
}
#[tauri::command]
async fn resolve_job(
    state: App<'_>,
    project_id: String,
    job_id: String,
    action: String,
    actor: String,
    reason: String,
) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.studio
            .resolve_job(&project_id, &job_id, &action, &actor, &reason)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn reduced_job(
    state: App<'_>,
    project_id: String,
    job_id: String,
    width: u32,
    height: u32,
) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.reduced_job(&project_id, &job_id, width, height)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn resolve_reduction(
    state: App<'_>,
    project_id: String,
    job_id: String,
    apply: bool,
) -> Reply<Snapshot> {
    blocking(state, move |e| {
        e.studio.resolve_reduction(&project_id, &job_id, apply)?;
        Ok(e.studio.snapshot(&project_id)?)
    })
    .await
}
#[tauri::command]
async fn rights(state: App<'_>, project_id: String, job_id: String) -> Reply<Rights> {
    blocking(state, move |e| Ok(e.studio.rights(&project_id, &job_id)?)).await
}
#[tauri::command]
async fn record_rights(
    state: App<'_>,
    project_id: String,
    job_id: String,
    input: RightsInput,
) -> Reply<Rights> {
    blocking(state, move |e| {
        Ok(e.studio.record_rights(&project_id, &job_id, input)?)
    })
    .await
}
#[tauri::command]
async fn mask_rights(state: App<'_>, project_id: String, digest: String) -> Reply<Rights> {
    blocking(state, move |e| {
        Ok(e.studio.mask_rights(&project_id, &digest)?)
    })
    .await
}
#[tauri::command]
async fn record_mask_rights(
    state: App<'_>,
    project_id: String,
    input: RightsInput,
) -> Reply<Rights> {
    blocking(state, move |e| {
        Ok(e.studio.record_mask_rights(&project_id, input)?)
    })
    .await
}
#[tauri::command]
async fn deliver(state: App<'_>, project_id: String, request: Delivery) -> Reply<String> {
    blocking(state, move |e| {
        Ok(gameart_engine::deliver(&e.studio, &project_id, request)?
            .display()
            .to_string())
    })
    .await
}
#[tauri::command]
async fn backup_project(state: App<'_>, project_id: String) -> Reply<Backup> {
    blocking(state, move |e| Ok(e.studio.backup_project(&project_id)?)).await
}
#[tauri::command]
async fn backups(state: App<'_>) -> Reply<Vec<Backup>> {
    blocking(state, move |e| Ok(e.studio.backups()?)).await
}
#[tauri::command]
async fn restore_project(state: App<'_>, backup_id: String) -> Reply<Project> {
    blocking(state, move |e| Ok(e.studio.restore_project(&backup_id)?)).await
}

#[cfg(all(test, windows, feature = "custom-protocol"))]
mod native_test;

fn start_engine(app: &tauri::App, path: &std::path::Path) -> anyhow::Result<()> {
    let engine = Arc::new(Engine::open(path)?);
    let worker = Arc::downgrade(&engine);
    app.manage(engine);
    thread::Builder::new()
        .name("gameart-queue".into())
        .spawn(move || {
            while let Some(engine) = worker.upgrade() {
                let mut busy = false;
                if let Ok(projects) = engine.studio.projects() {
                    for project in projects {
                        // Failures are visible in the persisted job state. Never log prompts or asset paths.
                        busy |= engine.tick(&project.id).unwrap_or(false);
                    }
                }
                if !busy {
                    thread::sleep(Duration::from_millis(750));
                }
            }
        })?;
    Ok(())
}

fn desktop() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default().invoke_handler(tauri::generate_handler![
        settings,
        diagnose,
        generation_trial,
        projects,
        create_project,
        save_project,
        snapshot,
        preview_batch,
        references,
        import_reference,
        reference_image,
        enqueue_batch,
        automatic_character,
        pause_queue,
        cancel_job,
        retry_job,
        trash_asset,
        restore_asset,
        image_data,
        reviews,
        review_asset,
        export_png,
        list_trends,
        add_trend,
        lm_models,
        prompt_ideas,
        plan_prompt,
        style_history,
        derive_reference,
        derive_style_reference,
        derive_expression_reference,
        resolve_job,
        reduced_job,
        resolve_reduction,
        rights,
        record_rights,
        mask_rights,
        record_mask_rights,
        deliver,
        backup_project,
        backups,
        restore_project
    ])
}

fn main() {
    let mut context = tauri::generate_context!();
    // Tauri derives both the project root and the default Windows WebView profile
    // from this identifier. Never migrate release projects on a development run.
    if cfg!(debug_assertions) {
        context.config_mut().identifier.push_str(".dev");
    }
    desktop()
        .setup(|app| {
            start_engine(app, &app.path().app_local_data_dir()?)?;
            Ok(())
        })
        .run(context)
        .expect("GameArt Studio 시작 실패. 실행 중인 창 및 데이터 폴더를 확인하세요.");
}
