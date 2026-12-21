import { useState } from "react";
import { api, type Job, type Snapshot } from "./api";
import { pending } from "./plan";

const stages: Record<string, string> = {
  connected: "서버 연결", loading: "모델 준비", sampling: "샘플링", decoding: "이미지 디코딩",
  polling: "서버 이력 조회", cancel_requested: "취소 요청", quarantine: "결과 격리", saving: "원본 저장",
};
const phases: Record<string, string> = {
  queue: "대기", load: "준비", inference: "추론", download: "다운로드", save: "저장", reconnect: "재연결",
};
export function timings(job: Job) {
  return Object.entries(phases).flatMap(([key, label]) => {
    const ms = job.timings?.[key];
    return ms === undefined ? [] : [`${label} ${(ms / 1000).toFixed(3)}초`];
  }).join(" · ");
}
interface Props {
  job: Job;
  id: string;
  busy: boolean;
  perform: (request: () => Promise<Snapshot>) => void;
}

export function JobProgress({ job }: { job: Job }) {
  const p = job.progress;
  if (job.state === "cancelled" && p?.stage === "quarantine") {
    return <div className="warn job-progress" role="status">결과 격리 · 납품에서 제외됨</div>;
  }
  if (!pending(job) || (!p && !job.cancelRequested)) return null;
  return <div className="flex job-progress" role="status">
    {job.cancelRequested && <span className="warn">취소 처리 중</span>}
    {!!p && <span>{stages[p.stage] ?? p.stage}</span>}
    {!!p && p.total > 0 && <>
      <progress aria-label={stages[p.stage] ?? p.stage} max={p.total} value={p.done} />
      <code>{p.done} / {p.total}</code>
    </>}
  </div>;
}

export function Resolve({ job, id, busy, perform }: Props) {
  const [actor, setActor] = useState("");
  const [reason, setReason] = useState("");
  const [action, setAction] = useState<"abandon" | "retry_check">("retry_check");
  return <details className="job-details">
    <summary className="accent">제출 여부 수동 판정</summary>
    <form className="form-grid reconcile" onSubmit={e => {
      e.preventDefault();
      if (!busy && actor.trim() && reason.trim()) perform(() => api.resolve(id, job.id, action, actor.trim(), reason.trim()));
    }}>
      <label>판정자<input required maxLength={100} value={actor} onChange={e => setActor(e.target.value)} /></label>
      <label>처리 방식<select value={action} onChange={e => setAction(e.target.value === "abandon" ? "abandon" : "retry_check")}>
        <option value="retry_check">기존 서버 작업 이력 재조회</option>
        <option value="abandon">이 작업 종료 및 납품 제외</option>
      </select></label>
      <label className="span">판정 근거<input required maxLength={4000} value={reason} onChange={e => setReason(e.target.value)} /></label>
      <p>{action === "abandon" ? "앱에서 이 작업을 종료합니다. 이미 시작된 서버 처리는 계속될 수 있습니다." :
        "저장된 서버 작업 번호로 대기열 재개 시 이력만 조회합니다."}</p>
      <button className="outline" disabled={busy || !actor.trim() || !reason.trim()}>판정 기록 및 적용</button>
    </form>
  </details>;
}

const smaller = (n: number) => Math.max(512, Math.floor(n * .75 / 16) * 16);
export function Reduce({ job, id, busy, perform }: Props) {
  const [width, setWidth] = useState(smaller(job.width));
  const [height, setHeight] = useState(smaller(job.height));
  if (job.width <= 512 && job.height <= 512) return <p>최소 생성 크기에 도달했습니다.</p>;
  const valid = width * height < job.width * job.height && width <= job.width && height <= job.height &&
    [width, height].every(v => v >= 512 && v % 16 === 0);
  return <details className="job-details">
    <summary className="accent">해상도 축소안 검토</summary>
    <form className="form-grid reconcile" onSubmit={e => {
      e.preventDefault();
      if (!busy && valid) perform(() => api.reduce(id, job.id, width, height));
    }}>
      <label>변경할 가로(px)<input type="number" min={512} max={job.width} step={16}
        value={width || ""} onChange={e => setWidth(Number(e.target.value))} /></label>
      <label>변경할 세로(px)<input type="number" min={512} max={job.height} step={16}
        value={height || ""} onChange={e => setHeight(Number(e.target.value))} /></label>
      <p>{job.width} × {job.height} → {width} × {height}px<br />
        {width * job.height !== height * job.width && "화면비가 달라집니다. "}원본 요청은 보존됩니다.</p>
      <button className="outline" disabled={busy || !valid}>축소 승인 후 새 작업 추가</button>
    </form>
  </details>;
}
