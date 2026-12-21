use crate::graph;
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
    pub fn server_info(&self) -> Result<(String, Value)> {
        let stats = self.read("/system_stats")?;
        let version = stats["system"]["comfyui_version"]
            .as_str()
            .context("ComfyUI 버전 누락")?;
        Ok((version.to_owned(), self.read("/object_info")?))
    }

    pub fn preflight(&self, edit: bool) -> Result<String> {
        let (version, nodes) = self.server_info()?;
        let check = if edit {
            graph::check_edit_nodes
        } else {
            graph::check_nodes
        };
        check(&nodes, &version).map_err(|e| anyhow::anyhow!("GRAPH_INCOMPATIBLE · {e}"))?;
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
        job: &Job,
        reference: Option<Vec<u8>>,
        unknown: &mut bool,
    ) -> Result<String> {
        let uploaded = match (&job.reference_id, reference) {
            (Some(rid), Some(bytes)) => Some(self.upload(rid, bytes)?),
            (None, None) => None,
            _ => bail!("선택한 참조 이미지와 작업 정보가 다릅니다."),
        };
        let requested = Uuid::new_v4().to_string();
        let payload = json!({
            "prompt":graph::build(job, uploaded.as_deref())?,
            "client_id":Uuid::new_v4().to_string(),
            "prompt_id": requested,
            "extra_data":{"gameart_job_id":job.id,"gameart_attempt":job.attempt}
        });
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
                return Ok(requested);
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
        Ok(requested)
    }

    pub fn monitor(
        &self,
        job: &Job,
        id: &str,
        unknown: &mut bool,
        mut on_running: impl FnMut() -> Result<()>,
    ) -> Result<String> {
        ensure!(
            Uuid::parse_str(id)?.to_string() == id,
            "올바르지 않은 서버 작업 ID"
        );
        let deadline = Instant::now() + Duration::from_secs(600);
        let mut running = false;
        let mut missing = 0;
        loop {
            let history = self.read(&format!("/history/{id}"))?;
            if let Some(entry) = history.get(id) {
                ensure!(
                    owns(&entry["prompt"], job, id),
                    "SUBMIT_UNKNOWN · 작업 소유 정보가 다릅니다."
                );
                let status = &entry["status"];
                if status["status_str"] == "error" {
                    *unknown = false;
                    let msg = status["messages"].to_string().to_lowercase();
                    if msg.contains("outofmemory")
                        || msg.contains("out of memory")
                        || msg.contains("cuda oom")
                    {
                        bail!(
                            "GPU_OOM · GPU 메모리 부족. 메모리 사용량과 생성 해상도를 확인하세요."
                        )
                    }
                    if msg.contains("no space left") || msg.contains("disk full") {
                        bail!("STORAGE_FULL · 서버 디스크 공간 부족");
                    }
                    bail!(
                        "INFERENCE_FAILED · ComfyUI에서 생성에 실패했습니다. 서버 기록을 확인하세요."
                    )
                }
                ensure!(
                    status["completed"] == true && status["status_str"] == "success",
                    "서버 완료 상태를 확인할 수 없습니다."
                );
                return filename(entry, job);
            }
            let queue = self.read("/queue")?;
            let active = queue["queue_running"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|e| owns(e, job, id));
            if active && !running {
                on_running()?;
                running = true;
            }
            if entries(&queue).any(|e| owns(e, job, id)) {
                missing = 0;
            } else {
                missing += 1;
            }
            ensure!(
                missing < 3 && Instant::now() < deadline,
                "SUBMIT_UNKNOWN · 실행 기록을 확인할 수 없습니다. 이력을 확인하세요."
            );
            sleep(Duration::from_secs(2));
        }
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
