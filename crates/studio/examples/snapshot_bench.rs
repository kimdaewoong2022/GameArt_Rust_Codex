//! Offline only. Run with `cargo run --release --locked -p gameart-studio --example snapshot_bench`.
//! Times the storage call and JSON generation, excluding Tauri IPC and WebView rendering.
use gameart_studio::Studio;
use serde_json::json;
use std::time::{Duration, Instant};
use uuid::Uuid;

const POLL: Duration = Duration::from_millis(750);
const SAMPLES: usize = 40;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn stats(mut times: Vec<Duration>) -> [f64; 3] {
    times.sort_unstable();
    // Nearest-rank percentiles in milliseconds, computed separately per series.
    [50, 95, 100].map(|p| {
        let rank = (p * times.len()).div_ceil(100);
        times[rank - 1].as_secs_f64() * 1000.0
    })
}

fn measure(count: usize) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("projects");
    let studio = Studio::open(&root)?;
    let pid = studio
        .create_project(serde_json::from_value(json!({
            "name":"항구", "genre":"모험", "aspect":"1:1",
            "style":{"palette":"청록","line":"잉크","detail":"중","lighting":"아침","exclusions":"로고"}
        }))?)?
        .id;
    for start in (0..count).step_by(100) {
        let seeds: Vec<_> = (start..(start + 100).min(count))
            .map(|seed| seed.to_string())
            .collect();
        studio.enqueue_batch(&pid, serde_json::from_value(json!({
            "batchId":Uuid::new_v4().to_string(), "version":1, "kind":"background",
            "mode":"simulation", "width":1024, "height":1024, "views":[""], "seeds":seeds,
            "excluded":[], "prompt":"A quiet fishing harbor in morning light, small boats on the water, ink contours."
        }))?)?;
    }

    let baseline = studio.snapshot(&pid)?;
    assert_eq!(baseline.jobs.len(), count);
    let bytes = serde_json::to_vec(&baseline)?.len();
    let mut query = Vec::with_capacity(SAMPLES);
    let mut encode = Vec::with_capacity(SAMPLES);
    let mut total = Vec::with_capacity(SAMPLES);
    for i in 0..SAMPLES {
        let start = Instant::now();
        let snapshot = studio.snapshot(&pid)?;
        let middle = Instant::now();
        let json = serde_json::to_vec(&snapshot)?;
        let end = Instant::now();
        assert_eq!(json.len(), bytes);
        query.push(middle - start);
        encode.push(end - middle);
        total.push(end - start);
        if i + 1 < SAMPLES {
            std::thread::sleep(POLL.saturating_sub(start.elapsed()));
        }
    }
    println!(
        "jobs={count} bytes={bytes} snapshot={:.3?} encode={:.3?} total={:.3?}",
        stats(query),
        stats(encode),
        stats(total),
    );

    // Leave a committed simulation attempt unfinished. Reopen without running a worker.
    let first = studio.claim_next(&pid, false)?.expect("queued job");
    assert_eq!(first.id, baseline.jobs[0].id);
    studio.pause_queue(&pid, true)?;
    drop(studio);
    let start = Instant::now();
    let studio = Studio::open(&root)?;
    let reopened = studio.snapshot(&pid)?;
    let elapsed = start.elapsed();
    assert!(reopened.paused && studio.claim_next(&pid, false)?.is_none());
    assert_eq!(reopened.jobs.len(), count);
    for (index, (old, job)) in baseline.jobs.iter().zip(&reopened.jobs).enumerate() {
        assert_eq!(old.id, job.id);
        assert_eq!(old.seed, job.seed);
        assert_eq!(job.state, "queued");
        assert_eq!(job.attempt, u32::from(index == 0));
    }
    let backup = studio.backup_project(&pid)?;
    let copy = studio.restore_project(&backup.id)?;
    assert_ne!(copy.id, pid);
    let restored = studio.snapshot(&copy.id)?;
    assert!(restored.paused);
    assert_eq!(restored.jobs.len(), count);
    for (old, job) in baseline.jobs.iter().zip(&restored.jobs) {
        assert_eq!(old.id, job.id);
        assert_eq!(old.seed, job.seed);
        assert_eq!(job.state, "cancelled");
    }
    studio.pause_queue(&copy.id, false)?;
    assert!(studio.claim_next(&copy.id, false)?.is_none());
    studio.pause_queue(&pid, false)?;
    let resumed = studio.claim_next(&pid, false)?.expect("recovered job");
    assert_eq!(resumed.id, first.id);
    assert_eq!(resumed.attempt, 2);
    studio.simulated(&pid, &resumed.id)?;
    assert_eq!(studio.job(&pid, &first.id)?.state, "simulated");
    println!(
        "jobs={count} reopen_and_snapshot_ms={:.3} recovery=ok restore=ok",
        elapsed.as_secs_f64() * 1000.0
    );
    Ok(())
}

fn main() -> Result<()> {
    println!("samples={SAMPLES} interval={POLL:?} times_ms=[p50,p95,max]");
    for count in [100, 500, 1_000] {
        measure(count)?;
    }
    Ok(())
}
