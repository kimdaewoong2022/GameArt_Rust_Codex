import { useState } from "react";
import { Activity, FlaskConical, LoaderCircle } from "lucide-react";
import type { Diagnosis, TrialRecord, TrialRequest } from "./api";
import { editAvailable, presetsFor } from "./plan";
import "./gpu.css";

function capacity(bytes: number | null) {
  if (bytes === null) return "탐지 불가";
  return (bytes / 2 ** 30).toLocaleString("ko-KR", { maximumFractionDigits: 1 }) + " GiB";
}

function Memory({ label, free, total }: { label: string; free: number | null; total: number | null }) {
  const valid = free !== null && total !== null && total > 0 && free >= 0 && free <= total;
  return <div className="memory">
    <div className="row"><span>{label}</span><small>가용 {capacity(free)} / 전체 {capacity(total)}</small></div>
    {valid && <meter min={0} max={total} value={free} aria-label={label + " 가용 용량"} />}
  </div>;
}

export function deviceAdvice({ hardware, server }: Diagnosis) {
  if (!server) return hardware?.nvidiaSmi
    ? "CUDA 장치 번호를 확인한 뒤 전용 서버를 시작하거나 기존 서버의 포트를 지정하세요."
    : "기존 로컬 서버를 연결하거나 CPU·Intel XPU 전용 환경을 설치해 시험할 수 있습니다.";
  const device = server.devices[0];
  const backend = server.backend ?? device?.kind;
  if (backend === "cpu") return "CPU 추론은 시스템 RAM을 사용하며 시간이 오래 걸릴 수 있습니다. 512×512 한 장부터 확인하세요.";
  if (backend === "xpu") return "Intel XPU 시험 환경입니다. 512×512 문구 생성과 저메모리 참조 편집을 각각 시험하세요.";
  if (backend === "rocm" || backend === "hip") return "AMD ROCm 서버입니다. 공유 설정에서 두 그래프를 각각 시험하세요. 이 장치의 실기 검증이 필요합니다.";
  if (backend !== "cuda" || !device) return "처리 장치의 지원 범위를 확인하지 못했습니다. 공유 설정에서 512×512로 먼저 시험하세요.";
  if (!device.vramTotal) return "VRAM 용량을 읽을 수 없습니다. 512×512 시험 후 크기를 정하세요.";
  if (device.vramTotal < 13 * 2 ** 30) return "저메모리 모드와 512×512 시험을 권장합니다. 모델을 불러오려면 추가 VRAM이나 시스템 RAM이 필요할 수 있습니다.";
  return "문구 생성과 참조 편집은 메모리 사용량이 다릅니다. 실제 사용할 크기별로 한 장씩 시험하세요.";
}

export function DeviceReport({ report }: { report: Diagnosis }) {
  const { hardware, server, settings } = report;
  if (!hardware) return null;
  const flags = server?.memoryFlags ?? [];
  const lowServer = ["--disable-dynamic-vram", "--lowvram", "--cpu-vae"].every(f => flags.includes(f))
    && !flags.includes("--enable-dynamic-vram");
  return <section className="devices" aria-label="그래픽 장치와 메모리">
    <div className="row">
      <h3 className="flex"><Activity className="accent" />서버 실행 환경</h3>
      <span className="tag">{settings.dedicatedComfy ? "전용 설정" : "공유 설정"} · {settings.comfyPort}</span>
    </div>
    {server ? <>
      <p>ComfyUI {server.version} · PyTorch {server.pytorchVersion ?? "탐지 불가"}
        {server.cudaDevice != null && " · 서버 --cuda-device " + server.cudaDevice}</p>
      <small>서버 메모리 옵션 · {server.memoryFlags?.join(" ") || "별도 옵션 미확인"}</small>
      {server.devices.length === 0 && <p className="warn">서버의 주 장치를 확인할 수 없습니다.</p>}
      {server.devices.map((device, i) => <div className="gpu-entry" key={i}>
        <div className="flex"><span className={i ? "tag" : "tag accent"}>{i ? "보조" : "주 장치"}</span>
          <strong>{device.name}</strong></div>
        <small>{(i === 0 && server.backend || device.kind).toUpperCase()}{device.index !== null && " · 논리 장치 " + device.index}</small>
        {device.kind !== "cpu" && <Memory label="서버 VRAM" free={device.vramFree} total={device.vramTotal} />}
      </div>)}
      <Memory label="서버 RAM" free={server.ramFree} total={server.ramTotal} />
    </> : <p className="warn">서버 장치를 확인할 수 없습니다. 연결 상태와 포트를 확인하세요. 시뮬레이션은 계속 사용할 수 있습니다.</p>}
    <div className="device-advice">
      <strong>{settings.lowMemory ? "저메모리" : "표준"} 기본 설정</strong>
      <p>{deviceAdvice(report)}</p>
      {settings.lowMemory && server && (server.backend ?? server.devices[0]?.kind) !== "cpu" && !lowServer &&
        <p className="warn">앱의 작은 기본 크기와 0.5MP 참조는 적용됩니다. 서버의 저메모리 옵션 조합은 확인되지 않았습니다. 기존 서버 설정은 유지됩니다.</p>}
    </div>
    <h3>내 PC</h3>
    <p>{hardware.os} · {hardware.arch}</p>
    {!hardware.nvidiaSmi && <p className="warn">nvidia-smi 탐지 불가 · Windows에서 확인한 장치 정보만 표시합니다.</p>}
    {!hardware.gpus.length && <p>그래픽 장치 정보를 가져오지 못했습니다.</p>}
    {hardware.gpus.map((gpu, i) => <div className="gpu-entry" key={i}>
      <strong>{gpu.name}</strong>
      <small>{gpu.index !== null && "nvidia-smi " + gpu.index + " · "}드라이버 {gpu.driver ?? "탐지 불가"}</small>
      <Memory label="로컬 VRAM" free={gpu.vramFree} total={gpu.vramTotal} />
    </div>)}
    <Memory label="로컬 RAM" free={hardware.ramFree} total={hardware.ramTotal} />
    {hardware.drives.map(d => <Memory key={d.name} label={d.name + " 저장공간"} free={d.free} total={d.total} />)}
    {!hardware.drives.length && <p>드라이브 용량 탐지 불가</p>}
    <small>가용량은 점검 시점의 값입니다. 서버의 논리 번호와 로컬 장치 번호는 다를 수 있습니다.</small>
  </section>;
}

function Result({ record, past }: { record: TrialRecord; past: boolean }) {
  return <div className="trial-record">
    <strong className={past ? "" : record.success ? "ok" : "warn"}>
      {past && "과거 환경 · "}{record.edit ? "참조 편집" : "문구 생성"} {record.width}×{record.height} · {record.success ? "성공" : "미완료"}
    </strong>
    <small>{record.lowMemory ? "저메모리" : "표준"} · {new Date(record.at).toLocaleString("ko-KR")} · {(record.elapsedMs / 1000).toFixed(2)}초</small>
    <p>{record.detail}</p>
  </div>;
}

export function TrialPanel({ report, changed, trial, run }: {
  report: Diagnosis | null;
  changed: boolean;
  trial?: TrialRequest;
  run?: (request: TrialRequest) => void;
}) {
  const [width, setWidth] = useState(512);
  const [height, setHeight] = useState(512);
  const [edit, setEdit] = useState(false);
  const low = !!report?.settings.lowMemory;
  const current = report?.trials?.filter(r => r.fingerprint === report.fingerprint && !!r.lowMemory === low) ?? [];
  const latest = current.find(r => r.width === width && r.height === height && r.edit === edit);
  const others = report?.trials?.filter(r => r !== latest) ?? [];
  const valid = width * height <= 1_572_864 && [width, height].every(v => v >= 512 && v <= 1536 && v % 16 === 0);
  const ready = report?.fingerprint && (edit ? editAvailable(report, low) : report.ready);
  const disabled = !ready || !!trial || changed || !valid || !run;
  if (!report) return null;
  return <section className="panel padded gpu-trials" aria-label="실제 생성 시험">
    <h2 className="flex"><FlaskConical />실제 생성 시험 <span className="tag accent">{low ? "저메모리" : "표준"}</span></h2>
    <p>호수 풍경 한 장으로 저장과 PNG 디코딩까지 확인합니다. 참조 편집은 내장 예시 그림을 사용합니다.</p>
    <fieldset disabled={!!trial} className="stack">
      <div className="segmented">{["문구 생성", "참조 편집"].map((label, i) =>
        <button key={label} aria-pressed={edit === !!i} onClick={() => setEdit(!!i)}>{label}</button>)}</div>
      <div className="flex sizes">
        {[[512, 512], [768, 512], ...presetsFor(low).slice(0, 3).map(([w, h]) => [w, h])].map(([w, h]) =>
          <button key={w + "x" + h} className="chip" aria-pressed={width === w && height === h}
            onClick={() => { setWidth(w); setHeight(h); }}>{w}×{h}</button>)}
      </div>
      <div className="flex">
        <label>시험 가로(px)<input type="number" min={512} max={1536} step={16} value={width || ""}
          onChange={e => setWidth(Number(e.target.value))} /></label>
        <label>시험 세로(px)<input type="number" min={512} max={1536} step={16} value={height || ""}
          onChange={e => setHeight(Number(e.target.value))} /></label>
      </div>
      {!valid && <p className="warn">512~1536 사이 16의 배수이며 전체 1,572,864픽셀 이하여야 합니다.</p>}
      <p>로컬 서버에 요청 1건을 보냅니다. 앱은 임시 프로젝트를 정리하며 ComfyUI에는 입력·결과와 이력이 남습니다.</p>
      {changed ? <p className="warn">설정을 저장하고 다시 점검하세요.</p> :
        !ready && <p className="warn">선택한 방식의 모델과 서버를 먼저 점검하세요.</p>}
      <button className="primary" disabled={disabled} onClick={() => {
        if (!disabled && report.fingerprint) run({ fingerprint: report.fingerprint, width, height, edit });
      }}>{trial ? <><LoaderCircle className="spin" />{trial.width}×{trial.height} 시험 중</> : "실제 1장 시험하기"}</button>
    </fieldset>
    <div aria-live="polite">
      {latest ? <Result record={latest} past={false} /> : <p>현재 환경 · 선택한 방식과 크기는 미시험</p>}
      {others.length > 0 && <details className="trial-log">
        <summary>다른 시험 기록 {others.length}건</summary>
        {others.map((record, i) => <Result key={i} record={record} past={!current.includes(record)} />)}
      </details>}
    </div>
  </section>;
}
