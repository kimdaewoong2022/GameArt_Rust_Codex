import { AlertCircle, CheckCircle2, CircleAlert, Copy, Cpu, LoaderCircle, RefreshCw, ShieldCheck } from "lucide-react";
import { useState } from "react";
import type { Diagnosis, Settings, TrialRequest } from "./api";
import { DeviceReport, TrialPanel } from "./GpuDiagnostics";
import { editAvailable } from "./plan";
import fontLicense from "pretendard/dist/LICENSE.txt?raw";
import models from "../../../scripts/models.json";
import "./model-help.css";

const totalGB = (models.reduce((sum, model) => sum + model.bytes, 0) / 1e9).toFixed(2);

function ModelHelp() {
  const [copy, setCopy] = useState<{ url: string; success: boolean }>();
  async function copyLink(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      setCopy({ url, success: true });
    } catch {
      setCopy({ url, success: false });
    }
  }

  return <details className="model-help">
    <summary>필수 모델 직접 받기 · {models.length}개 · {totalGB} GB</summary>
    <p>링크를 복사해 브라우저에서 직접 다운로드하세요. 아래 경로에 파일을 저장한 뒤 위에서 models 폴더를 지정하고 다시 점검하세요.</p>
    {models.map(({ name, filename, subdir, bytes, sha256, url }) =>
      <div className="model-file" key={filename}>
        <strong>{name}</strong>
        <small>{bytes.toLocaleString("ko-KR")}바이트</small>
        <code>models/{subdir}/{filename}</code>
        <div className="row">
          <button type="button" className="text-link" aria-label={`${name} 다운로드 링크 복사`}
            onClick={() => copyLink(url)}><Copy />링크 복사</button>
          <details><summary>SHA-256</summary><code>{sha256}</code></details>
        </div>
        {copy?.url === url && (copy.success
          ? <small className="ok" role="status">다운로드 링크를 복사했습니다.</small>
          : <label>주소를 선택해 Ctrl+C로 복사하세요.
            <input readOnly value={url} onFocus={event => event.currentTarget.select()} />
          </label>)}
      </div>)}
  </details>;
}

export function generationStatus(report: Diagnosis | null) {
  if (report?.status === "SETTINGS_INVALID") return "연결 설정 복구 필요";
  const edit = editAvailable(report, report?.settings.lowMemory);
  if (report?.ready) return edit ? "생성·편집 환경 준비됨" : "문구 생성 환경 준비됨";
  if (edit) return "참조 편집 환경 준비됨";
  return report?.status === "MODEL_ONLY" ? "모델 등록 필요" : "환경 확인 필요";
}

export function Diagnostics({ saved, diagnosis, busy, run, trial, testGeneration }: {
  saved: Settings;
  diagnosis: Diagnosis | null;
  busy: boolean;
  run: (settings: Settings) => void;
  trial?: TrialRequest;
  testGeneration?: (request: TrialRequest) => void;
}) {
  const [fields, set] = useState(saved);
  const ready = diagnosis?.ready && editAvailable(diagnosis, saved.lowMemory);
  const state = busy ? "모델과 로컬 환경을 확인하는 중" : generationStatus(diagnosis);
  const Indicator = busy ? LoaderCircle : ready ? ShieldCheck : CircleAlert;
  const changed = fields.modelDir !== saved.modelDir || fields.comfyPort !== saved.comfyPort ||
    fields.lmPort !== saved.lmPort || !!fields.dedicatedComfy !== !!saved.dedicatedComfy ||
    !!fields.lowMemory !== !!saved.lowMemory || (fields.serverBackend ?? "cuda") !== (saved.serverBackend ?? "cuda");
  return <div className="diagnostic two-col">
    <div className="stack">
    <section className="panel padded">
      <h2 className="flex"><Cpu />로컬 연결 설정</h2>
      {diagnosis?.status === "SETTINGS_INVALID" && <p className="warn" role="alert">
        기존 설정을 읽을 수 없어 기본값을 표시합니다. 폴더와 포트를 확인한 뒤 저장하면 기존 설정을 별도로 보관하고 서버 연결을 다시 점검합니다.
      </p>}
      <form onSubmit={e => { e.preventDefault(); if (!busy && !trial) run(fields); }}>
        <fieldset className="stack" disabled={busy || !!trial}>
        <label>ComfyUI 모델 폴더
          <input value={fields.modelDir} placeholder="자동 탐색" onChange={e => set({ ...fields, modelDir: e.target.value })} />
          <small>diffusion_models, text_encoders, vae가 있는 models 폴더입니다.</small>
        </label>
        {(["comfyPort", "lmPort"] as const).map(key =>
          <label key={key}>{key === "comfyPort" ? "ComfyUI 포트" : "LM Studio 포트 · 선택 사항"}
            <span className="flex"><code>127.0.0.1</code><input type="number" min={1} max={65535} required
              value={fields[key] || ""} onChange={e => set({ ...fields, [key]: Number(e.target.value),
                ...(key === "comfyPort" ? { dedicatedComfy: false } : {}) })} /></span>
          </label>)}
        <label className="flex"><input type="checkbox" checked={!!fields.dedicatedComfy}
          onChange={e => set({ ...fields, dedicatedComfy: e.target.checked })} />이 앱 전용 ComfyUI 서버</label>
        <p>전용 서버에서는 작업 소유권을 확인한 뒤 실행 중단을 요청합니다. 공유 서버에서 실행 중인 작업은 취소 시 결과를 격리합니다.</p>
        {fields.dedicatedComfy && <label>전용 서버 시작 장치
          <select value={fields.serverBackend ?? "cuda"} onChange={e => set({ ...fields, serverBackend: e.target.value as Settings["serverBackend"] })}>
            <option value="cuda">NVIDIA CUDA</option>
            <option value="xpu">Intel XPU · 실험적</option>
            <option value="cpu">CPU · 실험적</option>
          </select>
          <small>장치에 맞는 전용 환경을 먼저 설치하세요. 간편 실행기로 서버를 새로 시작할 때 적용됩니다. CUDA 장치 번호는 Start-Comfy.ps1 -ListDevices로 확인합니다.</small>
        </label>}
        <label className="flex"><input type="checkbox" checked={!!fields.lowMemory}
          onChange={e => set({ ...fields, lowMemory: e.target.checked })} />저메모리 모드를 기본으로 사용</label>
        <p>작업실의 기본 크기와 참조 전처리, 시험 생성에 적용합니다. 대기 중인 작업은 유지합니다.
          {fields.dedicatedComfy && fields.serverBackend !== "cpu" ? " 전용 GPU 서버를 새로 시작할 때 CPU로 일부 연산을 옮겨 RAM 사용량이 늘어날 수 있습니다." : " 실행 중인 서버 옵션은 유지됩니다."}</p>
        <button className="primary" disabled={busy}><RefreshCw className={busy ? "spin" : ""} />저장하고 다시 점검</button>
        <p>모델 무결성 확인 중에도 다른 화면에서 작업할 수 있습니다. LM Studio 없이도 직접 프롬프트를 작성할 수 있습니다.</p>
        </fieldset>
      </form>
      <ModelHelp />
      <details className="font-license"><summary>Pretendard 글꼴 라이선스</summary><pre>{fontLicense}</pre></details>
    </section>
    <TrialPanel report={diagnosis} changed={changed} trial={trial} run={testGeneration} />
    </div>
    <section className="panel report">
      <header>
        <h2 className={`flex ${busy ? "" : ready ? "accent" : "warn"}`}>
          <Indicator className={busy ? "spin" : ""} />{state}
        </h2>
        <p>FLUX.2 Klein 4B · 모델과 그래프 점검 결과입니다. 실제 생성은 별도로 시험하세요.</p>
      </header>
      {diagnosis && <DeviceReport report={diagnosis} />}
      {busy ? <div className="placeholder">대용량 파일 검증에 시간이 걸릴 수 있습니다.</div> :
        diagnosis?.checks.map(({ name, status, detail }, i) => {
          const Icon = status === "ok" ? CheckCircle2 : AlertCircle;
          return <div className="check-row" key={i}>
            <Icon className={status === "ok" ? "accent" : status === "warning" ? "warn" : "danger"} />
            <div><strong>{name}</strong><p>{detail}</p></div>
          </div>;
        })}
    </section>
  </div>;
}
