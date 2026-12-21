//! WebSocket notifications are advisory. Only a matching history record can
//! authorize a download, and only matching queue entries may be cancelled.
use super::*;
use gameart_studio::Studio;
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, TcpStream},
    time::{SystemTime, UNIX_EPOCH},
};
use tungstenite::{Message, WebSocket, client::client_with_config, protocol::WebSocketConfig};

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(crate) struct Run<'a> {
    pub(super) db: &'a Studio,
    pub(super) pid: &'a str,
    pub(super) job: &'a Job,
    pub(super) port: u16,
    pub(super) client_id: String,
    dedicated: bool,
}

impl<'a> Run<'a> {
    pub(crate) fn new(
        db: &'a Studio,
        pid: &'a str,
        job: &'a Job,
        port: u16,
        dedicated: bool,
    ) -> Self {
        Self {
            db,
            pid,
            job,
            port,
            client_id: Uuid::new_v4().to_string(),
            dedicated,
        }
    }

    pub(crate) fn time(&self, phase: &str, elapsed: Duration) -> Result<()> {
        Ok(self
            .db
            .set_timing(self.pid, &self.job.id, phase, elapsed.as_millis() as u64)?)
    }

    fn progress(&self, stage: &str, done: u32, total: u32) -> Result<()> {
        Ok(self
            .db
            .update_progress(self.pid, &self.job.id, self.job.attempt, stage, done, total)?)
    }

    pub(crate) fn cancelling(&self) -> Result<bool> {
        Ok(self.db.cancel_requested(self.pid, &self.job.id)?)
    }

    pub(crate) fn cancelled(&self, quarantine: bool) -> Result<()> {
        if quarantine {
            self.progress("quarantine", 0, 0)?;
        }
        Ok(self.db.cancelled(self.pid, &self.job.id)?)
    }

    pub(crate) fn connect(&self) -> Option<Events> {
        // Never follow a redirect or resolve a host. A failed upgrade just selects polling.
        let timeout = Duration::from_millis(500);
        let stream =
            TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), timeout).ok()?;
        stream.set_write_timeout(Some(timeout)).ok()?;
        stream.set_read_timeout(Some(timeout)).ok()?;
        let cfg = WebSocketConfig::default()
            .max_message_size(Some(1 << 20))
            .max_frame_size(Some(1 << 20));
        let url = format!(
            "ws://127.0.0.1:{}/ws?clientId={}",
            self.port, self.client_id
        );
        let (socket, _) = client_with_config(url, stream, Some(cfg)).ok()?;
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(120)))
            .ok()?;
        Some(Events {
            socket,
            sampler: graph::node_for(self.job, "SamplerCustomAdvanced")?,
            decode: graph::node_for(self.job, "VAEDecode")?,
            started: None,
            load: None,
            done: 0,
        })
    }

    fn history_times(&self, entry: &Value, load: Option<u64>) -> Result<()> {
        let messages = &entry["status"]["messages"];
        let at = |event: &str| {
            messages.as_array()?.iter().find(|pair| pair[0] == event)?[1]["timestamp"].as_u64()
        };
        if let Some(start) = at("execution_start") {
            if let Some(created) = entry["prompt"][3]["create_time"].as_u64() {
                self.time(
                    "queue",
                    Duration::from_millis(start.saturating_sub(created)),
                )?;
            }
            if let Some(end) = at("execution_success")
                .or_else(|| at("execution_error"))
                .or_else(|| at("execution_interrupted"))
            {
                let full = end.saturating_sub(start);
                // A restored job can reuse a measured boundary, never invent one.
                let load = load.or_else(|| self.job.timings.get("load").copied());
                if load.is_some_and(|v| v > full) {
                    self.time("load", Duration::from_millis(full))?;
                }
                self.time(
                    "inference",
                    Duration::from_millis(full.saturating_sub(load.unwrap_or_default())),
                )?;
            }
        }
        Ok(())
    }
}

pub(crate) struct Events {
    socket: WebSocket<TcpStream>,
    sampler: String,
    decode: String,
    started: Option<u64>,
    load: Option<u64>,
    done: u32,
}

enum Notice {
    Continue,
    PollNow,
    Disconnected,
}

impl Events {
    fn read(&mut self, run: &Run<'_>, id: &str, cancelling: bool) -> Result<Notice> {
        let text = match self.socket.read() {
            Ok(Message::Text(text)) => text,
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                return Ok(Notice::Continue);
            }
            Ok(Message::Close(_)) | Err(_) => return Ok(Notice::Disconnected),
            _ => return Ok(Notice::Continue),
        };
        let Ok(event) = serde_json::from_str::<Value>(&text) else {
            return Ok(Notice::Continue);
        };
        let data = &event["data"];
        if data["prompt_id"] != id {
            return Ok(Notice::Continue);
        }
        match event["type"].as_str().unwrap_or_default() {
            "execution_success" | "execution_error" | "execution_interrupted" => {
                return Ok(Notice::PollNow);
            }
            "executing" if data["node"].is_null() => return Ok(Notice::PollNow),
            _ if cancelling => (),
            "execution_start" => {
                self.started = data["timestamp"].as_u64();
                run.progress("loading", 0, 0)?;
            }
            "executing" if data["node"] == self.sampler && self.load.is_none() => {
                if let Some(start) = self.started {
                    let ms = now_ms().saturating_sub(start);
                    run.time("load", Duration::from_millis(ms))?;
                    self.load = Some(ms);
                }
                run.progress("sampling", 0, 0)?;
            }
            "executing" if data["node"] == self.decode => run.progress("decoding", 0, 0)?,
            "progress" if data["node"] == self.sampler => {
                if let (Some(done), Some(total)) = (data["value"].as_u64(), data["max"].as_u64())
                    && total > 0
                    && total <= u32::MAX as u64
                    && done <= total
                    && done > self.done as u64
                {
                    self.done = done as u32;
                    run.progress("sampling", self.done, total as u32)?;
                }
            }
            _ => (),
        }
        Ok(Notice::Continue)
    }
}

#[derive(Default)]
struct Cancellation {
    deleted: bool,
    interrupted: bool,
}

impl Local {
    fn scoped_cancel(
        &self,
        run: &Run<'_>,
        id: &str,
        q: &Value,
        sent: &mut Cancellation,
    ) -> Result<()> {
        let running = q["queue_running"]
            .as_array()
            .context("SUBMIT_UNKNOWN · 서버 실행 목록 오류")?;
        let pending = q["queue_pending"]
            .as_array()
            .context("SUBMIT_UNKNOWN · 서버 대기 목록 오류")?;
        if !entries(q).any(|e| e[1] == id) {
            return Ok(());
        }
        ensure!(
            entries(q).filter(|e| e[1] == id).count() == 1
                && entries(q).any(|e| owns(e, run.job, id)),
            "SUBMIT_UNKNOWN · 서버 작업 소유권이 다르거나 중복되었습니다."
        );
        let (path, body) = if !sent.deleted && pending.iter().any(|e| owns(e, run.job, id)) {
            ("/queue", json!({"delete":[id]}))
        } else if run.dedicated
            && !sent.interrupted
            && running.len() == 1
            && pending.is_empty()
            && owns(&running[0], run.job, id)
        {
            // v0.49.0 supports scoped interrupts. No unscoped fallback.
            ("/interrupt", json!({"prompt_id":id}))
        } else {
            return Ok(());
        };
        let response = self
            .http
            .post(format!("{}{path}", self.base))
            .json(&body)
            .send()
            .context("SUBMIT_UNKNOWN · 취소 응답 유실. 서버 기록을 확인하세요.")?;
        ensure!(
            response.status().is_success(),
            "SUBMIT_UNKNOWN · 서버 취소 요청을 확인하세요."
        );
        if path == "/queue" {
            sent.deleted = true;
        } else {
            sent.interrupted = true;
        }
        Ok(())
    }

    pub(crate) fn monitor(
        &self,
        run: &Run<'_>,
        id: &str,
        unknown: &mut bool,
        mut events: Option<Events>,
    ) -> Result<Option<String>> {
        ensure!(
            Uuid::parse_str(id)?.to_string() == id,
            "올바르지 않은 서버 작업 ID"
        );
        let job = run.job;
        let deadline = Instant::now() + Duration::from_secs(600);
        let mut poll = Instant::now();
        let mut running = false;
        let mut missing = 0;
        let mut sent = Cancellation::default();
        let mut cancelling = false;
        let mut load = None;
        run.progress(
            if events.is_some() {
                "connected"
            } else {
                "polling"
            },
            0,
            0,
        )?;
        loop {
            if !cancelling && run.cancelling()? {
                cancelling = true;
                run.progress("cancel_requested", 0, 0)?;
                poll = Instant::now();
            }
            if Instant::now() < poll {
                if let Some(ws) = events.as_mut() {
                    let notice = ws.read(run, id, cancelling)?;
                    load = ws.load;
                    match notice {
                        Notice::Continue => continue,
                        Notice::Disconnected => {
                            events = None;
                            if !cancelling {
                                run.progress("polling", 0, 0)?;
                            }
                        }
                        Notice::PollNow => (),
                    }
                } else {
                    sleep(Duration::from_millis(120));
                    continue;
                }
            }
            let history = self.read(&format!("/history/{id}"))?;
            if let Some(entry) = history.get(id) {
                ensure!(
                    owns(&entry["prompt"], job, id),
                    "SUBMIT_UNKNOWN · 작업 소유 정보가 다릅니다."
                );
                let status = &entry["status"];
                run.history_times(entry, load)?;
                if run.cancelling()?
                    && (status["completed"] == true || status["status_str"] == "error")
                {
                    run.cancelled(status["completed"] == true)?;
                    return Ok(None);
                }
                if status["status_str"] == "error" {
                    *unknown = false;
                    return Err(execution_error(status));
                }
                ensure!(
                    status["completed"] == true && status["status_str"] == "success",
                    "서버 완료 상태를 확인할 수 없습니다."
                );
                return filename(entry, job).map(Some);
            }
            let q = self.read("/queue")?;
            let active = q["queue_running"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|e| owns(e, job, id));
            if active && !running {
                run.db.running(run.pid, &job.id)?;
                running = true;
            }
            if cancelling {
                self.scoped_cancel(run, id, &q, &mut sent)?;
            }
            if entries(&q).any(|e| owns(e, job, id)) {
                missing = 0;
            } else {
                missing += 1;
                // A pending delete may race the transition to running or completion.
                if sent.deleted && missing >= 2 {
                    run.cancelled(false)?;
                    return Ok(None);
                }
            }
            ensure!(
                missing < 3 && Instant::now() < deadline,
                "SUBMIT_UNKNOWN · 실행 기록을 확인할 수 없습니다. 이력을 확인하세요."
            );
            poll = Instant::now()
                + if cancelling {
                    Duration::from_millis(350)
                } else {
                    Duration::from_secs(2)
                };
        }
    }
}

fn execution_error(status: &Value) -> anyhow::Error {
    let msg = status["messages"].to_string().to_lowercase();
    if [
        "outofmemory",
        "out of memory",
        "cuda oom",
        "cuda_error_out_of_memory",
    ]
    .iter()
    .any(|s| msg.contains(s))
    {
        anyhow::anyhow!("GPU_OOM · GPU 메모리 부족. GPU 점유량과 요청 크기를 확인하세요.")
    } else if msg.contains("no space left")
        || msg.contains("disk full")
        || msg.contains("winerror 112")
    {
        anyhow::anyhow!("STORAGE_FULL · 서버 디스크 공간 부족")
    } else {
        anyhow::anyhow!(
            "INFERENCE_FAILED · ComfyUI에서 생성에 실패했습니다. 서버 기록을 확인하세요."
        )
    }
}
