use crate::{graph, hardware::Server};
use anyhow::{Context, Result, bail, ensure};
use gameart_studio::Job;
use reqwest::{
    Url,
    blocking::{Client, Response, multipart},
    redirect,
};
use serde_json::{Value, json};
use std::{
    io::Read,
    thread::sleep,
    time::{Duration, Instant},
};
use uuid::Uuid;

mod live;
pub(crate) use live::{Run, now_ms, oom_hint};

pub(crate) const MAX_PNG: u64 = 32 * 1024 * 1024;
const MAX_JSON: u64 = 32 * 1024 * 1024;

pub(crate) struct Local {
    http: Client,
    base: String,
}

fn bounded(response: Response, limit: u64) -> Result<Vec<u8>> {
    ensure!(response.status().is_success(), "HTTP {}", response.status());
    let mut bytes = Vec::new();
    response.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "서버 응답 크기 초과");
    Ok(bytes)
}

impl Local {
    pub fn new(port: u16) -> Result<Self> {
        ensure!(port > 0, "포트는 1~65535 사이여야 합니다.");
        Ok(Self {
            http: Client::builder()
                .no_proxy()
                .redirect(redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(12))
                .retry(reqwest::retry::never())
                .build()?,
            base: format!("http://127.0.0.1:{port}"),
        })
    }

    fn get(&self, url: Url, limit: u64) -> Result<Vec<u8>> {
        for n in 0..3 {
            match self.http.get(url.clone()).send() {
                Ok(response) if n == 2 || !response.status().is_server_error() => {
                    return bounded(response, limit);
                }
                Err(e) if n == 2 => {
                    return Err(e.without_url())
                        .context("SERVER_OFFLINE · 로컬 연결과 포트를 확인하세요.");
                }
                _ => sleep(Duration::from_millis(150 << n)),
            }
        }
        unreachable!()
    }
    pub fn read(&self, route: &str) -> Result<Value> {
        let url = Url::parse(&format!("{}{route}", self.base))?;
        serde_json::from_slice(&self.get(url, MAX_JSON)?).context("서버 JSON 형식 오류")
    }

    pub(crate) fn release_idea_model(&self, instance: &str) -> Result<()> {
        let response = self
            .http
            .post(format!("{}/api/v1/models/unload", self.base))
            .json(&json!({"instance_id":instance}))
            .send()?;
        bounded(response, 65536)?;
        Ok(())
    }

    pub(crate) fn free_idle_models(&self) -> Result<()> {
        ensure!(
            self.system_stats()?.backend == "cuda",
            "ComfyUI GPU 서버를 확인하세요."
        );
        let queue = self.read("/queue")?;
        ensure!(
            ["queue_running", "queue_pending"]
                .iter()
                .all(|key| queue[*key].as_array().is_some_and(Vec::is_empty)),
            "ComfyUI에 진행 또는 대기 중인 작업이 있습니다. 완료 후 다시 시도하세요."
        );
        let response = self
            .http
            .post(format!("{}/free", self.base))
            .json(&json!({"unload_models":true,"free_memory":true}))
            .send()?;
        bounded(response, 65536)?;
        Ok(())
    }

    pub fn complete(&self, payload: &Value) -> Result<String> {
        let response = self
            .http
            .post(format!("{}/v1/chat/completions", self.base))
            .timeout(Duration::from_secs(120))
            .json(payload)
            .send()?;
        let data: Value = serde_json::from_slice(&bounded(response, 1024 * 1024)?)?;
        Ok(data["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_owned())
    }
    pub fn system_stats(&self) -> Result<Server> {
        // Other local services may be listening on the selected port. Do not
        // request node metadata, upload references or submit jobs to one.
        let response = self
            .http
            .get(format!("{}/system_stats", self.base))
            .timeout(Duration::from_secs(5))
            .send()
            .map_err(|e| {
                if e.is_connect() || e.is_timeout() {
                    anyhow::anyhow!(
                        "SERVER_OFFLINE · 로컬 서버가 응답하지 않습니다. 연결과 포트를 확인하세요."
                    )
                } else {
                    anyhow::anyhow!("PORT_CONFLICT · 이 포트의 HTTP 응답을 확인할 수 없습니다.")
                }
            })?;
        let status = response.status();
        if status.is_redirection() || status == reqwest::StatusCode::NOT_FOUND {
            bail!(
                "PORT_CONFLICT · /system_stats HTTP {status} · 다른 프로그램이 포트를 사용 중인지 확인하세요."
            )
        }
        let bytes =
            bounded(response, 256 * 1024).context("SERVER_OFFLINE · /system_stats 응답 오류")?;
        let stats = serde_json::from_slice(&bytes)
            .context("PORT_CONFLICT · ComfyUI의 /system_stats JSON 응답이 아닙니다.")?;
        Server::parse(&stats)
    }

    pub fn nodes(&self) -> Result<Value> {
        self.read("/object_info")
            .context("GRAPH_INCOMPATIBLE · ComfyUI 노드 목록을 가져오지 못했습니다.")
    }

    pub fn preflight(&self, job: &Job, settings: &crate::Settings) -> Result<String> {
        let server = self
            .system_stats()
            .context("GRAPH_INCOMPATIBLE · ComfyUI 연결 확인 실패")?;
        settings.check_backend(&server)?;
        let version = server.version;
        let nodes = self.nodes()?;
        graph::check_job_nodes(job, &nodes, &version)
            .map_err(|e| anyhow::anyhow!("GRAPH_INCOMPATIBLE · {e}"))?;
        Ok(version)
    }

    fn upload(&self, rid: &str, bytes: Vec<u8>) -> Result<String> {
        ensure!(
            Uuid::parse_str(rid)?.to_string() == rid,
            "잘못된 참조 이미지 ID"
        );
        // A stable UUID lets ComfyUI reuse identical uploads in a batch. A
        // collision with different content must never overwrite an existing input.
        let name = format!("{rid}.png");
        let part = multipart::Part::bytes(bytes)
            .file_name(name.clone())
            .mime_str("image/png")?;
        let form = multipart::Form::new()
            .text("type", "input")
            .text("subfolder", "gameart")
            .text("overwrite", "false")
            .part("image", part);
        let response = self
            .http
            .post(format!("{}/upload/image", self.base))
            .timeout(Duration::from_secs(60))
            .multipart(form)
            .send()
            .context("참조 이미지 업로드 실패")?;
        let file: Value = serde_json::from_slice(&bounded(response, 64 * 1024)?)?;
        ensure!(
            file["name"] == name && file["type"] == "input" && file["subfolder"] == "gameart",
            "참조 이미지의 서버 저장 위치가 일치하지 않습니다."
        );
        Ok(format!("gameart/{name}"))
    }

    // A known rejection may be retried by the user. All ambiguous responses
    // must be reconciled by GET. Never resubmit a POST.
    pub fn submit(
        &self,
        run: &Run<'_>,
        reference: Option<Vec<u8>>,
        unknown: &mut bool,
    ) -> Result<Option<String>> {
        let job = run.job;
        if run.cancelling()? {
            return Ok(None);
        }
        // Verify and prepare every source before uploading any of them. Only
        // byte-identical slots (never content and swatches) share an upload.
        let slots = graph::upload_ids(job);
        let mut inputs = Vec::new();
        match (slots[0].as_deref(), reference) {
            (Some(rid), Some(bytes)) => inputs.push((rid, bytes)),
            (None, None) => (),
            _ => bail!("선택한 참조 이미지와 작업 정보가 다릅니다."),
        }
        for (rid, name) in job.style_reference_ids().zip(slots[1..].iter().flatten()) {
            if Some(name) != slots[0].as_ref() {
                let (_, bytes) = crate::reference::checked(run.db, run.pid, rid)?;
                let bytes = if job.use_style_swatches {
                    crate::swatches::prepare(&bytes)?
                } else {
                    bytes
                };
                inputs.push((name.as_str(), bytes));
            }
        }
        let mut paths = std::collections::HashMap::new();
        for (rid, bytes) in inputs {
            if run.cancelling()? {
                return Ok(None);
            }
            paths.insert(rid, self.upload(rid, bytes)?);
        }
        let path = |id: &Option<String>| {
            id.as_deref()
                .and_then(|rid| paths.get(rid))
                .map(String::as_str)
        };
        let requested = Uuid::new_v4().to_string();
        let mut payload = json!({
            "prompt":graph::build_with_styles(job, path(&slots[0]),path(&slots[1]),path(&slots[2]))?,
            "client_id":run.client_id,
            "prompt_id": requested,
            "extra_data":{"gameart_job_id":job.id,"gameart_attempt":job.attempt}
        });
        // The server graph alone does not describe local compositing.
        if graph::has_composite(job) {
            payload["extra_data"]["gameart_composite"] = json!(graph::graph_hash_for_job(job));
        }
        if run.cancelling()? {
            return Ok(None);
        }
        // Persist our own UUID before the first byte of the irreversible POST.
        if let Err(err) = run.db.record_prompt(run.pid, &job.id, &requested, run.port) {
            if run.cancelling()? {
                return Ok(None);
            }
            return Err(err.into());
        }
        *unknown = true;
        let response = self
            .http
            .post(format!("{}/prompt", self.base))
            .json(&payload)
            .send();
        if let Ok(r) = response {
            if r.status() == reqwest::StatusCode::BAD_REQUEST {
                *unknown = false;
                bail!(
                    "GRAPH_INCOMPATIBLE · 서버가 그래프를 거부했습니다. 노드 및 모델 등록을 확인하세요."
                )
            }
            if let Ok(data) = bounded(r, 1024 * 1024)
                && let Ok(v) = serde_json::from_slice::<Value>(&data)
                && v["prompt_id"] == requested
                && v["node_errors"].as_object().is_some_and(|o| o.is_empty())
            {
                return Ok(Some(requested));
            }
        }
        let history = self.read(&format!("/history/{requested}")).ok();
        let queue = self.read("/queue").ok();
        let matches = history
            .iter()
            .map(|h| &h[&requested]["prompt"])
            .chain(queue.iter().flat_map(entries))
            .filter(|e| owns(e, job, &requested))
            .count();
        ensure!(
            matches == 1,
            "SUBMIT_UNKNOWN · 응답 유실. 중복 생성을 피하기 위해 서버 이력을 확인하세요."
        );
        Ok(Some(requested))
    }

    pub fn download(&self, name: &str) -> Result<Vec<u8>> {
        let mut url = Url::parse(&format!("{}/view", self.base))?;
        url.query_pairs_mut()
            .append_pair("filename", name)
            .append_pair("type", "output")
            .append_pair("subfolder", "gameart");
        self.get(url, MAX_PNG)
    }
}

fn entries(q: &Value) -> impl Iterator<Item = &Value> {
    ["queue_running", "queue_pending"]
        .into_iter()
        .filter_map(|key| q[key].as_array())
        .flatten()
}

fn owns(entry: &Value, job: &Job, id: &str) -> bool {
    entry[1] == id
        && entry[3]["gameart_job_id"] == job.id
        && entry[3]["gameart_attempt"] == job.attempt
        && match entry[3].get("gameart_composite") {
            Some(hash) => graph::has_composite(job) && *hash == graph::graph_hash_for_job(job),
            None => !graph::has_composite(job),
        }
        && entry[2][graph::output(job)]["inputs"]["filename_prefix"] == graph::prefix(job)
        && graph::matches_reference(&entry[2], job)
}

fn filename(entry: &Value, job: &Job) -> Result<String> {
    let outputs = entry["outputs"][graph::output(job)]["images"]
        .as_array()
        .context("출력 이미지 없음")?;
    ensure!(
        outputs.len() == 1
            && outputs[0]["type"] == "output"
            && outputs[0]["subfolder"] == "gameart",
        "출력 수 또는 위치 불일치"
    );
    let name = outputs[0]["filename"].as_str().context("출력 이름 없음")?;
    let start = format!("{}_{}_", job.id, job.attempt);
    ensure!(
        name.len() <= 120
            && name.starts_with(&start)
            && name.ends_with(".png")
            && name[..name.len() - 4]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "올바르지 않은 출력 이름"
    );
    Ok(name.into())
}
