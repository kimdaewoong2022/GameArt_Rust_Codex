import { AlertCircle, CheckCircle2, CircleAlert, Cpu, LoaderCircle, RefreshCw, ShieldCheck } from "lucide-react";
import { useState } from "react";
import type { Diagnosis, Settings } from "./api";
import fontLicense from "pretendard/dist/LICENSE.txt?raw";

export function generationStatus(report: Diagnosis | null) {
  if (report?.ready) return report.editReady ? "생성·참조 편집 가능" : "문구로만 생성 가능";
  if (report?.editReady) return "참조 편집만 가능";
  return report?.status === "MODEL_ONLY" ? "모델 본체만 확인됨" : "환경 확인 필요";
}

export function Diagnostics({ saved, diagnosis, busy, run }: {
  saved: Settings;
  diagnosis: Diagnosis | null;
  busy: boolean;
  run: (settings: Settings) => void;
}) {
  const [fields, set] = useState(saved);
  const ready = diagnosis?.ready && diagnosis.editReady;
  const state = busy ? "모델과 로컬 환경을 확인하는 중" : generationStatus(diagnosis);
  const Indicator = busy ? LoaderCircle : ready ? ShieldCheck : CircleAlert;
  return <div className="diagnostic two-col">
    <section className="panel padded">
      <h2 className="flex"><Cpu />로컬 연결 설정</h2>
      <form className="stack" onSubmit={e => { e.preventDefault(); run(fields); }}>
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
        <button className="primary" disabled={busy}><RefreshCw className={busy ? "spin" : ""} />저장하고 다시 점검</button>
        <p>모델 무결성 확인 중에도 다른 화면에서 작업할 수 있습니다. LM Studio 없이도 직접 프롬프트를 작성할 수 있습니다.</p>
      </form>
      <details className="font-license"><summary>Pretendard 글꼴 라이선스</summary><pre>{fontLicense}</pre></details>
    </section>
    <section className="panel report">
      <header>
        <h2 className={`flex ${busy ? "" : ready ? "accent" : "warn"}`}>
          <Indicator className={busy ? "spin" : ""} />{state}
        </h2>
        <p>FLUX.2 Klein 4B · distilled</p>
      </header>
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
