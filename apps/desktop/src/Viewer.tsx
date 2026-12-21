import * as Dialog from "@radix-ui/react-dialog";
import { useEffect, useState } from "react";
import { CheckCheck, Download, LoaderCircle, Undo2, X, ZoomIn } from "lucide-react";
import { api, type Job, type Reference, type Review, type ReviewInput, type Snapshot } from "./api";
import { directionSummary } from "./ArtDirection";
import { timings } from "./JobControls";
import { RightsPanel } from "./RightsPanel";
import { jobName, successful, timestamp } from "./plan";
import { decisions } from "./Results";
import { StyleHistory } from "./ProjectForm";
import { useReferences } from "./ReferencePicker";
import { useImage } from "./useImage";

const checklist = {
  character: ["얼굴형·머리", "의상·색상", "비율·포즈", "장비 좌우", "잘림·여백", "문자·로고"],
  background: ["원근·지평선", "주요 구조물", "광원·색상", "플레이 영역", "UI 가독성", "문자·로고"],
};

function Comparison({ job, snapshot, src }: { job: Job; snapshot: Snapshot; src: string }) {
  const [other, setOther] = useState(job.referenceId ? "reference" : "");
  const [zoom, setZoom] = useState(100);
  const [overlay, setOverlay] = useState(false);
  const [opacity, setOpacity] = useState(50);
  const reference = other === "reference";
  const compare = useImage(snapshot.project.id, reference ? job.referenceId : other, reference ? "reference" : "output");
  const candidates = snapshot.jobs.filter(j => successful(j) && j.id !== job.id);
  const layered = !!compare.src && overlay;
  return <section className="comparison">
    <div className="row">
      <select aria-label="비교할 이미지" value={other} onChange={e => setOther(e.target.value)} disabled={!candidates.length && !job.referenceId}>
        <option value="">비교할 이미지 선택</option>
        {job.referenceId && <option value="reference">이 작업의 참조 이미지{layered ? "" : " · 오른쪽"}</option>}
        {candidates.map(j => <option key={j.id} value={j.id}>{jobName(j)} · {j.seed} · {j.id.slice(0, 8)}</option>)}
      </select>
      <label className="flex"><input type="checkbox" checked={overlay} disabled={!other}
        onChange={e => setOverlay(e.target.checked)} />겹쳐 보기</label>
    </div>
    {compare.error && <p className="danger">{compare.error}</p>}
    <div className="viewport">
      <div className={layered ? "sheet layered" : "sheet"} style={{ width: zoom + "%", height: zoom + "%" }}>
        {src && <img src={src} alt="검수 이미지" />}
        {compare.src && <img src={compare.src} alt={reference ? "참조 이미지" : "비교 이미지"} style={{ opacity: layered ? opacity / 100 : 1 }} />}
      </div>
    </div>
    <div className="row">
      <label className="flex"><ZoomIn />{zoom}%<input aria-label="확대" type="range" min={100} max={400} step={25}
        value={zoom} onChange={e => setZoom(Number(e.target.value))} /></label>
      {layered && <label className="flex">비교본 불투명도<input type="range" value={opacity}
        onChange={e => setOpacity(Number(e.target.value))} /></label>}
    </div>
  </section>;
}

function ReferenceHistory({ projectId, id }: { projectId: string; id: string }) {
  const { items, error } = useReferences(projectId);
  const item = items.find(r => r.id === id);
  return <>
    <div><dt>참조 이미지</dt><dd>{item ? `${item.name} · ${item.width} × ${item.height} px` : id}</dd>
      {error && <p className="danger">{error}</p>}</div>
    {item && <div><dt>참조 PNG SHA-256</dt><dd>{item.sha256}</dd></div>}
  </>;
}

function History({ projectId, job, reuse }: { projectId: string; job: Job; reuse: () => void }) {
  const out = job.output!;
  return <section className="stack">
    <button className="outline" onClick={reuse}><Undo2 />설정 불러오기</button>
    <StyleHistory projectId={projectId} version={job.version} />
    <p lang="en" className="readable">{job.prompt}</p>
    <dl>
      {job.parentJobId && <div><dt>기준본 작업</dt><dd>{job.parentJobId}</dd></div>}
      {job.revisionOf && <div><dt>수정 원본</dt><dd>{job.revisionOf}</dd></div>}
      {job.reducedFrom && <div><dt>해상도 축소 전 작업</dt><dd>{job.reducedFrom}</dd></div>}
      {timings(job) && <div><dt>구간별 시간</dt><dd>{timings(job)}</dd></div>}
      {directionSummary(job) && <div><dt>장면 및 고정 요소</dt><dd className="readable">{directionSummary(job)}</dd></div>}
      {job.referenceId && <ReferenceHistory projectId={projectId} id={job.referenceId} />}
      {[
        ["작업 ID", job.id], ["등록", timestamp(job.createdAt)], ["시드", job.seed], ["스타일", "v" + job.version],
        ["실제 크기", `${out.width} × ${out.height} px`], ["처리 시간", (out.elapsedMs / 1000).toFixed(2) + "초"],
        ["ComfyUI", out.serverVersion], ["모델 SHA-256", out.modelHash], ["그래프 SHA-256", out.graphHash], ["PNG SHA-256", out.sha256],
      ].map(([title, value]) => <div key={title}><dt>{title}</dt><dd>{value}</dd></div>)}
    </dl>
  </section>;
}

const modelEvidence = ["FLUX.2 Klein 4B", "Qwen 3 4B 인코더", "FLUX.2 VAE", "독창성·타인 권리 검토"];

function Export({ projectId, job, busy, act }: {
  projectId: string; job: Job; busy: boolean; act: (task: () => Promise<void>) => void;
}) {
  const [confirmed, setConfirmed] = useState(false);
  const evidenceItems = job.referenceId ? [...modelEvidence, "참조 이미지 사용 권한"] : modelEvidence;
  const [folder, setFolder] = useState("");
  return <form className="stack" onSubmit={e => {
    e.preventDefault();
    const form = new FormData(e.currentTarget);
    const field = (name: string) => String(form.get(name) ?? "").trim();
    if (!confirmed || !field("actor") || evidenceItems.some(item => !field(item))) return;
    setFolder("");
    act(async () => setFolder(await api.export(projectId, job.id, {
      actor: field("actor"), name: field("name"), rightsConfirmed: confirmed,
      evidence: evidenceItems.map(item => `${item} — ${field(item)}`).join("\n"),
    })));
  }}>
    <p>원본 크기의 PNG를 내부 확인용으로 출력합니다. 외부 납품 전에는 별도의 권리 검토가 필요합니다.</p>
    <label>파일 이름 · 영문, 숫자, _ 또는 -<input name="name" pattern="[A-Za-z0-9_\-]+" required
      maxLength={60} defaultValue={`${job.kind}_${job.id.slice(0, 8)}`} /></label>
    <label>검토자<input name="actor" required pattern=".*\S.*" /></label>
    {evidenceItems.map(item => <label key={item}>{item}<input name={item} pattern=".*\S.*" required placeholder="검토 근거를 입력하세요" /></label>)}
    <label className="flex"><input type="checkbox" required checked={confirmed}
      onChange={e => setConfirmed(e.target.checked)} />내부 사용 권리를 확인했습니다.</label>
    <button disabled={busy || !confirmed} className="primary"><Download />내부 시안 출력</button>
    {folder && <p className="ok" role="status">저장 폴더<br />{folder}</p>}
  </form>;
}

export function Viewer({ snapshot, job, close, reuse, changed, derive }: {
  snapshot: Snapshot;
  job: Job;
  close: () => void;
  reuse: () => void;
  changed: () => void;
  derive?: (reference?: Reference) => void;
}) {
  const projectId = snapshot.project.id;
  const [tab, setTab] = useState("검수");
  const [rows, setRows] = useState<Review[]>();
  const [input, setInput] = useState<ReviewInput>({ status: "approved", actor: "", notes: "", checklist: [] });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const image = useImage(projectId, job.id);
  const items = checklist[job.kind];
  const valid = input.actor.trim() && (input.status === "approved" ? input.checklist.length === items.length : input.notes.trim());
  useEffect(() => {
    let current = true;
    api.reviews(projectId, job.id).then(r => { if (current) setRows(r); }).catch(e => { if (current) setError(String(e)); });
    return () => { current = false; };
  }, [projectId, job.id]);
  const act = async (task: () => Promise<void>) => {
    if (busy) return;
    setError(""); setNotice(""); setBusy(true);
    try { await task(); } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  return <Dialog.Root open onOpenChange={open => { if (!open && !busy) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="scrim" />
      <Dialog.Content className="viewer panel" aria-describedby={undefined}>
        <header className="row">
          <Dialog.Title className="flex">{jobName(job)} <small>시드 {job.seed} · 스타일 v{job.version}</small>
            <span className="tag accent">{!rows ? "확인 중" : rows.length ? decisions[rows[0].status] : "미검수"}</span>
          </Dialog.Title>
          <Dialog.Close aria-label="닫기" className="icon" disabled={busy}><X /></Dialog.Close>
        </header>
        <Comparison job={job} snapshot={snapshot} src={image.src} />
        <aside>
          <div className="segmented">
            {["검수", "생성 이력", "권리", "시안 출력"].map(name =>
              <button key={name} aria-pressed={tab === name} disabled={busy}
                onClick={() => { setTab(name); setNotice(""); }}>{name}</button>)}
          </div>
          {(error || image.error) && <p className="danger" role="alert">{error || image.error}</p>}
          {busy && <LoaderCircle className="spin" />}
          {notice && <p role="status" className="ok">{notice}</p>}
          {tab === "생성 이력" && <History projectId={projectId} job={job} reuse={reuse} />}
          {tab === "권리" && <RightsPanel projectId={projectId} jobId={job.id} changed={changed} operating={setBusy} />}
          {tab === "검수" && <form className="stack" onSubmit={e => {
            e.preventDefault();
            if (!valid || !rows || !image.src) return;
            void act(async () => {
              setRows(await api.review(projectId, job.id, input)); changed();
              setNotice("검수 이력을 저장했습니다.");
              setInput({ ...input, checklist: [], notes: "" });
            });
          }}>
            {derive && rows?.length && image.src ? rows[0].status === "approved" ?
              <button type="button" className="outline" disabled={busy}
                onClick={() => void act(async () => derive(await api.derive(projectId, job.id)))}>기준본으로 파생 제작</button> :
              <button type="button" className="outline" disabled={busy}
                onClick={() => derive()}>검수 지시로 수정본 만들기</button> : null}
            <div className="form-grid">
              {items.map(item => <label key={item} className="flex"><input type="checkbox"
                checked={input.checklist.includes(item)} onChange={e => setInput({ ...input, checklist: e.target.checked ?
                  [...input.checklist, item] : input.checklist.filter(value => value !== item) })} />{item}</label>)}
            </div>
            <label>검수자<input required value={input.actor} onChange={e => setInput({ ...input, actor: e.target.value })} /></label>
            <label>검수 결과<select value={input.status} onChange={e => setInput({ ...input, status: e.target.value as ReviewInput["status"] })}>
              {Object.entries(decisions).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
            </select></label>
            <label>의견<textarea value={input.notes} onChange={e => setInput({ ...input, notes: e.target.value })}
              placeholder="수정 요청 또는 반려 시 사유를 작성하세요." /></label>
            <p>모든 항목을 확인한 뒤 채택할 수 있습니다.</p>
            <button className="primary" disabled={busy || !rows || !valid || !image.src}><CheckCheck />검수 기록 저장</button>
            {rows?.map((row, i) => <div className="review" key={i}>
              <strong>{decisions[row.status]} · {row.actor}</strong>
              <small>{timestamp(row.createdAt)}</small><p>{row.notes}</p><small>{row.checklist.join(" · ")}</small>
            </div>)}
          </form>}
          {tab === "시안 출력" && (rows?.[0]?.status === "approved" && image.src ?
            <Export projectId={projectId} job={job} busy={busy} act={act} /> : <p>채택된 이미지만 출력할 수 있습니다.</p>)}
        </aside>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
