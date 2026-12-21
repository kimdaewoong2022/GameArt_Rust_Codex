#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gameart_engine::{Brief, Diagnosis, Engine, Plan, Proof, Settings};
use gameart_studio::{
    Batch, Combo, Project, ProjectInput, Reference, Review, ReviewInput, Snapshot, Trend,
    TrendInput,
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
async fn diagnose(state: App<'_>, settings: Settings) -> Reply<Diagnosis> {
    blocking(state, move |e| e.diagnose(settings)).await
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
async fn lm_models(state: App<'_>) -> Reply<Vec<String>> {
    blocking(state, Engine::lm_models).await
}
#[tauri::command]
async fn plan_prompt(
    state: App<'_>,
    project_id: String,
    model_id: String,
    brief: String,
    locked: String,
    changes: String,
    trend_ids: Vec<String>,
) -> Reply<Plan> {
    blocking(state, move |e| {
        e.plan_prompt(
            &project_id,
            Brief {
                model_id,
                brief,
                locked,
                changes,
                trend_ids,
            },
        )
    })
    .await
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let engine = Arc::new(Engine::open(&app.path().app_local_data_dir()?)?);
            app.manage(engine.clone());
            thread::Builder::new()
                .name("gameart-queue".into())
                .spawn(move || {
                    loop {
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
        })
        .invoke_handler(tauri::generate_handler![
            settings,
            diagnose,
            projects,
            create_project,
            save_project,
            snapshot,
            preview_batch,
            references,
            import_reference,
            reference_image,
            enqueue_batch,
            pause_queue,
            cancel_job,
            retry_job,
            image_data,
            reviews,
            review_asset,
            export_png,
            list_trends,
            add_trend,
            lm_models,
            plan_prompt
        ])
        .run(tauri::generate_context!())
        .expect("GameArt Studio 시작 실패. 실행 중인 창 및 데이터 폴더를 확인하세요.");
}
