import { useEffect, useRef, useState } from "react";
import { ArrowRight, CircleX, FileImage, Images, ListVideo, Pause, Play, RotateCw, ScanEye, Undo2 } from "lucide-react";
import { api, type Job, type Snapshot } from "./api";
import { jobName, pending, successful, timestamp } from "./plan";
import { JobProgress, Reduce, Resolve, timings } from "./JobControls";

const states: Record<string, string> = {
  queued: "대기", submitting: "제출 중", submitted: "서버 대기", running: "실행 중", saving: "저장 중",
  succeeded: "생성 완료", simulated: "시험 완료", cancelled: "취소", failed: "실패", needs_review: "서버 확인 필요", uncertain: "제출 불명",
};
export const decisions = { approved: "채택", revision: "수정 요청", rejected: "반려" };
const attention = (j: Job) => ["failed", "needs_review", "uncertain"].includes(j.state);

interface ResultProps {
  snapshot: Snapshot;
  open: (job: Job) => void;
  workshop: () => void;
}
interface QueueProps extends ResultProps {
  reuse: (job: Job) => void;
  busy: boolean;
  perform: (request: () => Promise<Snapshot>) => void;
}

function Empty({ gallery, workshop }: Pick<ResultProps, "workshop"> & { gallery?: boolean }) {
  const Icon = gallery ? Images : ListVideo;
  return <div className="panel placeholder empty">
    <Icon /><h2>{gallery ? "생성된 이미지가 없습니다" : "대기열이 비어 있습니다"}</h2>
    <p>{gallery ? "실제 생성이 끝난 이미지를 여기에서 비교하고 검수하세요." : "작업실에서 시드와 변형을 선택하고 대기열에 추가하세요."}</p>
    <button className="outline" onClick={workshop}>작업실로 이동 <ArrowRight /></button>
  </div>;
}

const filters = [
  ["전체", (_: Job) => true], ["대기·진행", pending],
  ["완료", (job: Job) => successful(job) || job.state === "simulated"], ["확인 필요", attention],
] as const;

export function Queue({ snapshot, busy, open, reuse, workshop, perform }: QueueProps) {
  const { project: { id }, jobs, paused } = snapshot;
  const [tab, setTab] = useState(0);
  const visible = jobs.filter(filters[tab][1]).sort((a, b) => {
    if (pending(a) && pending(b)) return a.createdAt - b.createdAt;
    return Number(pending(b)) - Number(pending(a)) || b.createdAt - a.createdAt;
  });
  return <section className="stack">
    <div className="row">
      <div className="flex">
        {filters.map(([name, when], i) => <button key={name} aria-pressed={i === tab} className="chip" onClick={() => setTab(i)}>
          {name} {jobs.filter(when).length}
        </button>)}
      </div>
      <button disabled={busy} className={paused ? "primary" : "outline"} onClick={() => perform(() => api.pause(id, !paused))}>
        {paused ? <><Play />대기열 재개</> : <><Pause />다음 작업부터 일시정지</>}
      </button>
    </div>
    {paused && <p className="warn">일시정지 중입니다. 이미 시작된 작업은 끝까지 처리합니다.</p>}
    {!jobs.length ? <Empty workshop={workshop} /> :
      <div className="panel jobs">
        {!visible.length && <div className="placeholder">이 상태의 작업이 없습니다.</div>}
        {visible.map(job => {
          const verify = ["uncertain", "needs_review"].includes(job.state);
          return <article key={job.id} className="job">
            <div className="job-row">
              <div>
                <strong>{jobName(job)}</strong>
                <small>{job.mode === "real" ? "실제 생성" : "시뮬레이션"} · 스타일 v{job.version} · {job.width} × {job.height}</small>
              </div>
              <div><code>{job.seed}</code><small>{timestamp(job.createdAt)} · 시도 {job.attempt}</small></div>
              <span className={`tag ${attention(job) ? "warn" : successful(job) ? "ok" : pending(job) ? "accent" : ""}`}>
                {states[job.state] ?? job.state}
              </span>
              <div className="actions">
                {job.state === "queued" && <button className="outline" disabled={busy}
                  onClick={() => perform(() => api.cancel(id, job.id))}><CircleX />취소</button>}
                {job.mode === "real" && ["submitting", "submitted", "running"].includes(job.state) &&
                  <button className="outline" disabled={busy || job.cancelRequested}
                    title="공유 서버에서 실행 중이라면 결과만 격리합니다."
                    onClick={() => perform(() => api.cancel(id, job.id))}><CircleX />취소 요청</button>}
                {job.state === "failed" && <button className="outline" disabled={busy}
                  onClick={() => perform(() => api.retry(id, job.id))}><RotateCw />재시도</button>}
                {successful(job) && <button className="outline" onClick={() => open(job)}><ScanEye />검수</button>}
                {!verify && <button onClick={() => reuse(job)} className="icon" title="설정 불러오기" aria-label="설정 불러오기">
                  <Undo2 /></button>}
              </div>
            </div>
            <JobProgress job={job} />
            {verify && <p className="warn">중복 방지를 위해 자동 재전송하지 않습니다. ComfyUI 이력에서 작업 {job.id}을 확인하세요.</p>}
            {job.error && <p className="danger">{job.error}</p>}
            {job.state === "needs_review" && <Resolve {...{ job, id, busy, perform }} />}
            {job.state === "failed" && job.error?.includes("GPU_OOM") && <Reduce {...{ job, id, busy, perform }} />}
            <details className="job-details"><summary>확정 프롬프트 및 처리 시간</summary><p lang="en">{job.prompt}</p>
              {!!job.reducedFrom && <p>축소 전 작업 · {job.reducedFrom}</p>}
              {timings(job) && <p>{timings(job)}</p>}
            </details>
          </article>;
        })}
      </div>}
  </section>;
}

function Thumbnail({ projectId, job, open }: {
  projectId: string; job: Job; open: () => void;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  const [visible, setVisible] = useState(false);
  const [src, setSrc] = useState("");
  const [error, setError] = useState("");
  const review = job.latestReviewStatus ? decisions[job.latestReviewStatus] : "미검수";
  useEffect(() => {
    const observer = new IntersectionObserver(entries => setVisible(entries[0].isIntersecting), { rootMargin: "250px" });
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    if (!visible) { setSrc(""); return; }
    let current = true;
    api.image(projectId, job.id).then(url => { if (current) setSrc(url); }).catch(e => { if (current) setError(String(e)); });
    return () => { current = false; };
  }, [projectId, job.id, visible]);
  return <button className="panel tile" onClick={open} ref={ref}>
    <div className="tile-image">{src ? <img src={src} alt={jobName(job)} /> : <FileImage />}</div>
    <div className="row">
      <div><strong>{jobName(job)}</strong><small>시드 {job.seed} · v{job.version}</small></div>
      <span className={`tag ${review === "채택" ? "ok" : ""}`}>{review}</span>
    </div>
    {error && <p className="danger">{error}</p>}
  </button>;
}

export function Gallery({ snapshot, open, workshop }: ResultProps) {
  const jobs = snapshot.jobs.filter(successful).sort((a, b) => b.createdAt - a.createdAt);
  return !jobs.length ? <Empty gallery workshop={workshop} /> :
    <div className="gallery">{jobs.map(job => <Thumbnail key={job.id} job={job}
      open={() => open(job)} projectId={snapshot.project.id} />)}</div>;
}
