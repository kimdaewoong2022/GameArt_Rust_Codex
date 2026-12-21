import { useEffect, useRef, useState } from "react";
import { ArrowRight, CircleX, FileImage, Images, ListVideo, Pause, Play, RotateCw, ScanEye, Trash2, Undo2 } from "lucide-react";
import { api, type Job, type Snapshot } from "./api";
import { awaitingCheck, isTrashed, jobName, pending, successful, timestamp, variants } from "./plan";
import { useReferences } from "./ReferencePicker";
import { useImage } from "./useImage";
import { AssetAction, type MoveAsset } from "./AssetAction";
import { JobProgress, Reduce, Resolve, timings } from "./JobControls";

const states: Record<string, string> = {
  queued: "대기", submitting: "제출 중", submitted: "서버 대기", running: "실행 중", saving: "저장 중",
  succeeded: "생성 완료", simulated: "시험 완료", cancelled: "취소", failed: "실패", needs_review: "서버 확인 필요", uncertain: "제출 불명",
};
export const decisions = { approved: "채택", revision: "수정 요청", rejected: "반려" };
const manualCheck = (j: Job) => successful(j) && !j.latestReviewStatus &&
  !!j.quality?.startsWith("수동 검수 필요");
const attention = (j: Job) => ["failed", "needs_review", "uncertain"].includes(j.state) || manualCheck(j);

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
  ["완료", (job: Job) => (successful(job) && !awaitingCheck(job)) || job.state === "simulated"], ["확인 필요", attention],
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
              <span className={`tag ${attention(job) ? "warn" : pending(job) ? "accent" : successful(job) ? "ok" : ""}`}>
                {isTrashed(job) ? "휴지통" : awaitingCheck(job) ? "자동 검사 대기" : states[job.state] ?? job.state}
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
                {!verify && !isTrashed(job) && <button onClick={() => reuse(job)} className="icon" title="설정 불러오기" aria-label="설정 불러오기">
                  <Undo2 /></button>}
              </div>
            </div>
            {!awaitingCheck(job) && <JobProgress job={job} />}
            {successful(job) && job.quality && !awaitingCheck(job) && <small className={manualCheck(job) ? "quality warn" : "quality"}>자동 검사 · {job.quality}</small>}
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

function Thumbnail({ projectId, job, open, move }: {
  projectId: string; job: Job; open: () => void; move: MoveAsset;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  const [visible, setVisible] = useState(false);
  const [src, setSrc] = useState("");
  const [error, setError] = useState("");
  const review = job.latestReviewStatus ? decisions[job.latestReviewStatus] : "미검수";
  const trashed = isTrashed(job);
  useEffect(() => {
    if (typeof IntersectionObserver === "undefined") { setVisible(true); return; }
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
  return <article className={`asset-card panel ${trashed ? "in-trash" : ""}`}>
    <button className="tile" onClick={open} ref={ref}
      aria-label={`${jobName(job)} 시드 ${job.seed} ${trashed ? "보관 정보" : "검수"}`}>
      <div className="tile-image">{src ? <img src={src} alt={jobName(job)} /> : <FileImage />}</div>
      {error && <p className="danger">{error}</p>}
      <div className="row">
        <div><strong>{jobName(job)}</strong>
          <small>{trashed ? timestamp(job.trashedAt!) + " 이동" : `시드 ${job.seed} · v${job.version}`}</small>
          {job.quality && <small className={manualCheck(job) ? "warn" : ""}>{job.retryOf && "재생성 · "}{job.quality}</small>}
        </div>
        {!trashed && <span className={`tag ${review === "채택" ? "ok" : ""}`}>{review}</span>}
      </div>
    </button>
    <AssetAction compact job={job} move={move} src={src} />
  </article>;
}

const reviewFilters = [
  ["전체", (_: Job) => true],
  ["기초 검사 통과 · 미검수", (j: Job) => !j.latestReviewStatus && j.quality === "기초 검사 통과"],
  ["수동 검수 필요", manualCheck],
  ["자동 재생성", (j: Job) => !!j.retryOf],
] as const;

interface ReferenceGroup {
  reference: string;
  version: number;
  seed: string;
  jobs: Job[];
}

function referenceGroups(live: Job[], all: Job[]) {
  const byId = new Map(all.map(job => [job.id, job]));
  const groups = new Map<string, ReferenceGroup>();
  for (const job of live) {
    if (!job.quality || !job.referenceId) continue;
    const seed = (job.retryOf && byId.get(job.retryOf)?.seed) || job.seed;
    const key = [job.referenceId, job.version, seed].join("/");
    const group = groups.get(key) ?? { reference: job.referenceId, version: job.version, seed, jobs: [] };
    group.jobs.push(job);
    groups.set(key, group);
  }
  return groups;
}

function ReferenceFilter({ projectId, groups, value, select, hide, toggle, paired }: {
  projectId: string; groups: Map<string, ReferenceGroup>; value: string;
  select: (value: string) => void; hide: boolean; toggle: (hide: boolean) => void; paired: number;
}) {
  const { items, error } = useReferences(projectId);
  const names = new Map(items.map(item => [item.id, item.name]));
  const image = useImage(projectId, groups.get(value)?.reference, "reference");
  return <div className="flex review-source">
    {image.src && <img src={image.src} alt="검수 기준본" />}
    <label>기준본과 시작 시드
      <select aria-label="기준본과 시작 시드" value={value} onChange={e => select(e.target.value)}>
        <option value="">전체 이미지</option>
        {[...groups].map(([key, group]) => <option key={key} value={key}>
          {names.get(group.reference) ?? "기준본"} · {group.reference.slice(0, 8)} · v{group.version} · 시드 {group.seed} · {group.jobs.length}장
        </option>)}
      </select>
    </label>
    {paired > 0 && <label className="flex"><input type="checkbox" checked={hide}
      onChange={e => toggle(e.target.checked)} />재생성 전 원본 숨기기 ({paired})</label>}
    {(error || image.error) && <small className="danger">{error || image.error}</small>}
  </div>;
}

export function Gallery({ snapshot, open, workshop, move }: ResultProps & { move: MoveAsset }) {
  const [trash, showTrash] = useState(false);
  const [filter, setFilter] = useState(0);
  const [source, setSource] = useState("");
  const [hideOriginals, setHideOriginals] = useState(false);
  const live = snapshot.jobs.filter(successful).sort((a, b) => b.createdAt - a.createdAt);
  const removed = snapshot.jobs.filter(isTrashed).sort((a, b) => b.trashedAt! - a.trashedAt!);
  const hasChecks = live.some(j => j.quality);
  const groups = referenceGroups(live, snapshot.jobs);
  const group = groups.get(source);
  const scoped = group?.jobs ?? live;
  const replaced = new Set(scoped.flatMap(j => j.retryOf ? [j.retryOf] : []));
  const paired = scoped.filter(j => replaced.has(j.id)).length;
  const visible = hideOriginals ? scoped.filter(j => !replaced.has(j.id)) : scoped;
  const jobs = trash ? removed : hasChecks ? visible.filter(reviewFilters[filter][1]) : live;
  if (!trash && group) {
    const rank = (j: Job) => variants.character.findIndex(([, view]) => view === j.view);
    jobs.sort((a, b) => rank(a) - rank(b));
  }
  return <div className="stack">
    <div className="row gallery-tabs">
      <div className="segmented">
        <button aria-pressed={!trash} onClick={() => showTrash(false)} data-gallery="active"><Images />검수 목록 {live.length}</button>
        <button aria-pressed={trash} onClick={() => showTrash(true)} data-gallery="trash"><Trash2 />휴지통 {removed.length}</button>
      </div>
      {trash && <p>원본과 검수 이력을 보관합니다. 복원 후 다시 사용할 수 있습니다.</p>}
    </div>
    {!trash && groups.size > 0 && <ReferenceFilter projectId={snapshot.project.id} groups={groups}
      value={group ? source : ""} select={value => { setSource(value); setFilter(0); }}
      hide={hideOriginals} toggle={setHideOriginals} paired={paired} />}
    {!trash && hasChecks && <div className="flex" role="group" aria-label="자동 검사 결과 필터">
      {reviewFilters.map(([label, matches], index) => <button key={label} className="chip"
        aria-pressed={filter === index} onClick={() => setFilter(index)}>{label} {visible.filter(matches).length}</button>)}
    </div>}
    {jobs.length > 0 ? <div className="gallery">{jobs.map(job => <Thumbnail key={job.id} job={job} move={move}
      open={() => open(job)} projectId={snapshot.project.id} />)}</div> : trash ?
      <div className="panel placeholder empty"><Trash2 /><h2>휴지통이 비어 있습니다</h2>
        <button className="outline" onClick={() => showTrash(false)}>검수 목록으로 돌아가기</button></div> :
      live.length ? <div className="panel placeholder empty"><h2>이 조건에 해당하는 이미지가 없습니다</h2>
        <button className="outline" onClick={() => { setSource(""); setHideOriginals(false); setFilter(0); }}>전체 이미지 보기</button></div> :
      <Empty gallery workshop={workshop} />}
  </div>;
}
