import { useCallback, useEffect, useState } from "react";
import { CheckCircle2, Crosshair, FileArchive, LoaderCircle, ShieldAlert, X } from "lucide-react";
import { api, type DeliveryItem, type Job, type Rights, type Snapshot } from "./api";
import { jobName, successful } from "./plan";
import { useImage } from "./useImage";
import { Blockers, RightsPanel } from "./RightsPanel";
import "./delivery.css";

export function itemFor(job: Job): DeliveryItem {
  return {
    jobId: job.id, name: job.kind + "_" + job.id.slice(0, 8), format: "png",
    width: job.width, height: job.height, fit: "original", cropConfirmed: false,
    pivot: [.5, job.kind === "character" ? .95 : .5], mask: null,
    edgeConfirmed: false, framingConfirmed: false,
  };
}

function validName(name: string) {
  return /^[A-Za-z0-9_-]{1,80}$/.test(name) && !/^(CON|AUX|PRN|NUL|COM\d|LPT\d)$/i.test(name);
}

export function issue(item: DeliveryItem) {
  if (!validName(item.name)) return "예약어를 제외한 영문, 숫자, 밑줄, 하이픈만 사용하세요.";
  if (![item.width, item.height].every(n => Number.isInteger(n) && n >= 1 && n <= 8192) ||
    item.width * item.height > 16777216) return "가로·세로 1~8,192px, 최대 16,777,216픽셀까지 가능합니다.";
  if (item.pivot.some(n => !Number.isFinite(n) || n < 0 || n > 1)) return "피벗을 0~1로 지정하세요.";
  if (item.fit === "crop" && !item.cropConfirmed) return "가운데 자르기 결과를 확인하세요.";
  if (item.mask && (!item.edgeConfirmed || !item.maskRights?.origin.trim() || !item.maskRights.evidence.trim())) {
    return "마스크의 출처와 권한을 기록하고 흰색·검은색 배경에서 경계를 확인하세요.";
  }
  if (!item.framingConfirmed) return "구도와 여백을 확인하세요.";
  return "";
}

type DeliveryDraft = DeliveryItem & { maskDigest?: string };
type MaskReports = Record<string, Rights | undefined>;
type Patch = (change: Partial<DeliveryDraft>) => void;
interface EditorProps { job: Job; item: DeliveryDraft; patch: Patch }
interface MaskProps extends EditorProps {
  projectId: string;
  loading: (value: boolean) => void;
  reportMask: (digest: string, report?: Rights) => void;
}

// Hash the exact PNG bytes sent to Rust, including the file's original encoding.
export async function digestForMask(encoded: string) {
  const raw = atob(encoded);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), value => value.toString(16).padStart(2, "0")).join("");
}

// The same digest may appear on several items. Use one current project decision
// for all of them, and never forward UI-only fields or stale proofs to Rust.
export function prepareItem(draft: DeliveryDraft, reports: MaskReports, today = new Date().toISOString().slice(0, 10)): DeliveryItem {
  const { maskDigest, maskRights: _prior, ...item } = draft;
  if (!item.mask || !maskDigest) return item;
  const report = reports[maskDigest];
  const key = "mask:" + maskDigest;
  const latest = report?.sources.find(source => source.key === key)?.history[0];
  if (!latest || latest.key !== key || report?.blockers.length || latest.status !== "approved" ||
    latest.scope !== "delivery" || (latest.expiresAt && latest.expiresAt < today)) return item;
  const { origin, evidence, attribution } = latest;
  return { ...item, maskRights: { origin, evidence, attribution } };
}

export function checkMaskPixels(data: Uint8ClampedArray) {
  let opaque = false;
  let transparent = false;
  for (let i = 0; i < data.length; i += 4) {
    const value = data[i];
    if (data[i + 1] !== value || data[i + 2] !== value || data[i + 3] !== 255) {
      throw new Error("마스크는 불투명한 회색조 이미지여야 합니다.");
    }
    opaque ||= value === 255;
    transparent ||= value === 0;
  }
  if (!opaque || !transparent) throw new Error("마스크에 흰색과 검은색 영역이 모두 필요합니다.");
}

export async function maskData(file: File, job: Job): Promise<string> {
  if (file.size < 29 || file.size > 12 * 1024 * 1024) throw new Error("12MiB 이하의 PNG를 선택하세요.");
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",")[1]);
    reader.onerror = () => reject(new Error("파일을 읽을 수 없습니다."));
    reader.readAsDataURL(file);
  });
  const head = new DataView(Uint8Array.from(atob(data.slice(0, 40)), s => s.charCodeAt(0)).buffer);
  if (head.getUint32(0) !== 0x89504e47 || head.getUint32(4) !== 0x0d0a1a0a ||
      head.getUint32(12) !== 0x49484452) {
    throw new Error("불투명한 회색조 PNG를 선택하세요.");
  }
  if (head.getUint32(16) !== job.width || head.getUint32(20) !== job.height) {
    throw new Error(`원본과 같은 ${job.width} × ${job.height}px 마스크가 필요합니다.`);
  }
  const image = new Image();
  image.src = "data:image/png;base64," + data;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = job.width; canvas.height = job.height;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("마스크 픽셀을 확인할 수 없습니다.");
  ctx.drawImage(image, 0, 0);
  checkMaskPixels(ctx.getImageData(0, 0, job.width, job.height).data);
  return data;
}

function Proof({ item, job, src }: Omit<EditorProps, "patch"> & { src: string }) {
  const [zoom, setZoom] = useState(1);
  if (!item.width || !item.height || !src) return null;
  const ratio = item.width / item.height;
  const relative = job.width / job.height / ratio;
  const cover = item.fit === "crop";
  const byWidth = cover ? relative <= 1 : relative >= 1;
  const maskImage = item.mask ? `url(data:image/png;base64,${item.mask})` : undefined;
  return <div>
    <div className="mask-review">
      {(item.mask ? ["#000", "#fff"] : ["#000"]).map(background => <div className="proof-frame" key={background}>
        <div style={{ width: `${zoom * 100}%`, height: `${zoom * 100}%` }} className="proof-space">
          <div className="proof" style={{ background, aspectRatio: ratio,
            width: ratio > 1 ? "100%" : ratio * 100 + "%" }}>
            <img src={src} alt={background === "#000" ? "검은색 배경 확인" : "흰색 배경 확인"}
              style={{ width: (byWidth ? 1 : relative) * 100 + "%", height: (byWidth ? 1 / relative : 1) * 100 + "%",
                maskImage, maskMode: "luminance", maskSize: "100% 100%" }} />
            <Crosshair style={{ left: item.pivot[0] * 100 + "%", top: item.pivot[1] * 100 + "%" }} />
          </div>
        </div>
      </div>)}
    </div>
    <div className="row"><small>십자 표시가 피벗입니다.</small>
      <label className="flex">확대 {zoom}배<input type="range" min={1} max={5} value={zoom}
        onChange={e => setZoom(Number(e.target.value))} /></label></div>
  </div>;
}

function Mask({ item, job, patch, projectId, loading, reportMask }: MaskProps) {
  const [error, setError] = useState("");
  return <div className="stack">
    <label>알파 마스크 · 회색조 PNG, 선택 사항
      <input type="file" accept="image/png,.png" onChange={async e => {
        const file = e.target.files?.[0]; e.target.value = "";
        if (!file) return;
        setError(""); loading(true);
        try {
          const mask = await maskData(file, job);
          const maskDigest = await digestForMask(mask);
          patch({ mask, maskDigest, edgeConfirmed: false, framingConfirmed: false });
        } catch (e) { setError(String(e)); }
        finally { loading(false); }
      }} />
    </label>
    {error && <p role="alert" className="danger">{error}</p>}
    {item.mask && <>
      <button className="outline" onClick={() => {
        setError(""); patch({ mask: null, maskDigest: undefined, edgeConfirmed: false, framingConfirmed: false });
      }}><X />마스크 해제</button>
      <label className="flex"><input type="checkbox" checked={item.edgeConfirmed}
        onChange={e => patch({ edgeConfirmed: e.target.checked })} />흰색·검은색 배경에서 마스크 경계를 확인했습니다.</label>
      {item.maskDigest && <div className="mask-rights stack">
        <h3>마스크 권리 검토</h3>
        <p>이 프로젝트에서 동일한 마스크를 사용하는 모든 납품 항목에 적용됩니다.</p>
        <RightsPanel key={item.maskDigest} projectId={projectId} digest={item.maskDigest} reportMask={reportMask} operating={loading} />
      </div>}
    </>}
  </div>;
}

function Editor({ job, item, patch, projectId, loading, reportMask }: MaskProps) {
  const image = useImage(projectId, job.id);
  const resize = (v: Partial<DeliveryItem>) => patch({ ...v, cropConfirmed: false, edgeConfirmed: false, framingConfirmed: false });
  return <>
    {image.error ? <p className="danger">{image.error}</p> : <Proof item={item} job={job} src={image.src} />}
    <div className="form-grid">
      <label>파일 이름 · 확장자 제외<input value={item.name} maxLength={60} onChange={e => patch({ name: e.target.value })} /></label>
      <label>형식<select value={item.format} onChange={e => patch({ format: e.target.value as DeliveryItem["format"] })}>
        <option value="png">PNG</option><option value="webp">무손실 WebP</option>
      </select></label>
      <label className="span">크기 조정<select value={item.fit} onChange={e => {
        const fit = e.target.value as DeliveryItem["fit"];
        resize(fit === "original" ? { fit, width: job.width, height: job.height } : { fit });
      }}>
        <option value="original">원본 크기 유지</option>
        <option value="pad">비율 유지 · 여백 추가</option><option value="crop">가운데 자르기</option>
      </select></label>
      {(["width", "height"] as const).map(key => <label key={key}>{key === "width" ? "가로" : "세로"}(px)
        <input type="number" min={1} max={8192} disabled={item.fit === "original"}
          value={item[key] || ""} onChange={e => resize({ [key]: Number(e.target.value) })} /></label>)}
      {([0, 1] as const).map(i => <label key={i}>피벗 {i ? "Y" : "X"} · 0~1
        <input type="number" min={0} max={1} step="any" value={Number.isNaN(item.pivot[i]) ? "" : item.pivot[i]}
          onChange={e => {
            const pivot: [number, number] = [...item.pivot];
            pivot[i] = e.target.valueAsNumber;
            patch({ pivot, framingConfirmed: false });
          }} /></label>)}
    </div>
    {item.fit === "pad" && <p>{item.mask ? "투명" : "검은색"} 여백이 생길 수 있습니다.</p>}
    {item.fit === "crop" && <label className="flex"><input type="checkbox" checked={item.cropConfirmed}
      onChange={e => patch({ cropConfirmed: e.target.checked })} />가운데 자르기를 승인합니다.</label>}
    <Mask {...{ item, job, patch, loading, projectId, reportMask }} />
    <label className="flex"><input type="checkbox" disabled={!image.src} checked={item.framingConfirmed}
      onChange={e => patch({ framingConfirmed: e.target.checked })} />
      {job.kind === "character" ? "피벗, 신체와 장비의 잘림 및 전신 위아래 5% 여백을 확인했습니다." :
        "구조물, 플레이 영역과 UI 여백을 확인했습니다."}</label>
    {issue(item) && <p className="warn">{issue(item)}</p>}
  </>;
}

export function DeliveryPage({ snapshot, revision, open, operating }: {
  snapshot: Snapshot; revision: number; open: (job: Job) => void; operating?: (value: boolean) => void;
}) {
  const projectId = snapshot.project.id;
  const jobs = snapshot.jobs.filter(successful);
  const approved = jobs.filter(job => job.latestReviewStatus === "approved");
  const [selection, setItems] = useState<DeliveryDraft[]>([]);
  const items = selection.filter(row => jobs.some(j => j.id === row.jobId));
  const [maskReports, setMaskReports] = useState<MaskReports>({});
  const reportMask = useCallback((digest: string, report?: Rights) => {
    setMaskReports(current => ({ ...current, [digest]: report }));
  }, []);
  const [active, setActive] = useState("");
  const [actor, setActor] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const loading = (value: boolean) => { setBusy(value); operating?.(value); };
  const [error, setError] = useState("");
  const [output, setOutput] = useState("");
  const [reports, setReports] = useState<Record<string, Rights>>({});
  const [reportError, setReportError] = useState("");
  const job = jobs.find(j => j.id === active);
  const item = items.find(i => i.jobId === active);
  const ids = items.map(i => i.jobId).join(",");
  const approvals = jobs.map(j => j.id + j.latestReviewStatus).join(",");
  useEffect(() => {
    // A review opened from this page can trash one of the selected images.
    if (items.length === selection.length) return;
    setItems(items);
    if (!item) setActive(items[0]?.jobId ?? "");
    setOutput(""); setError("");
  }, [items, selection, item]);
  useEffect(() => {
    let current = true;
    setReports({}); setReportError("");
    if (ids) {
      const inspect = async () => {
        for (const id of ids.split(",")) {
          const rights = await api.rights(projectId, id);
          if (!current) return;
          setReports(existing => ({ ...existing, [id]: rights }));
        }
      };
      inspect().catch(e => { if (current) setReportError(String(e)); });
    }
    return () => { current = false; };
  }, [projectId, ids, revision, approvals]);
  const duplicate = new Set(items.map(i => i.name.toLowerCase())).size < items.length;
  const valid = (i: DeliveryDraft) => !issue(prepareItem(i, maskReports)) && reports[i.jobId]?.blockers.length === 0 && approved.some(j => j.id === i.jobId);
  const count = items.filter(valid).length;
  const ready = items.length > 0 && items.length <= 100 && count === items.length && !duplicate &&
    !!actor.trim() && validName(name);
  const deliver = async () => {
    if (!ready || busy || !items.every(valid)) return;
    setError(""); loading(true); setOutput("");
    try {
      setOutput(await api.deliver(projectId, { name, actor: actor.trim(), items: items.map(i => prepareItem(i, maskReports)) }));
    }
    catch (e) { setError(String(e)); }
    finally { loading(false); }
  };
  const patch: Patch = values => setItems(list => list.map(i => i.jobId === active ? { ...i, ...values } : i));
  const available = jobs.filter(j => j.latestReviewStatus === "approved" || items.some(i => i.jobId === j.id));

  return <fieldset className="delivery" disabled={busy} onChange={() => { setOutput(""); setError(""); }}>
    <div className="stack">
      <section className="panel padded stack">
        <header className="row">
          <h2>채택본 {approved.length}개</h2>
          <button className="text-link" disabled={!approved.length} onClick={() => {
            const all = approved.map(j => items.find(i => i.jobId === j.id) ?? itemFor(j));
            setItems(all); setActive(all[0].jobId); setOutput("");
          }}>전체 선택</button>
        </header>
        {!available.length && <p>이미지 검수에서 채택한 결과가 여기에 표시됩니다.</p>}
        <div className="delivery-list">
          {available.map(j => {
            const row = items.find(i => i.jobId === j.id);
            return <div key={j.id} className={`delivery-row flex ${j.id === active ? "current" : ""}`}>
              <input type="checkbox" aria-label={`${jobName(j)} ${j.seed} 납품 선택`}
                checked={!!row} onChange={e => {
                  if (e.target.checked) { setItems([...items, itemFor(j)]); setActive(j.id); }
                  else {
                    const remaining = items.filter(i => i.jobId !== j.id);
                    setItems(remaining);
                    if (active === j.id) setActive(remaining[0]?.jobId ?? "");
                  }
                }} />
              <button onClick={() => row ? setActive(j.id) : open(j)}>
                <div>{jobName(j)}<small>시드 {j.seed} · {j.id.slice(0, 8)}</small></div>
                {row && (valid(row) ? <CheckCircle2 className="ok" /> : <ShieldAlert className="warn" />)}
              </button>
            </div>;
          })}
        </div>
      </section>
      <section className="panel padded stack">
        <h2>납품 묶음 <small>{count} / {items.length} 준비 완료</small></h2>
        <label>묶음 이름<input value={name} maxLength={60} placeholder="영문, 숫자, 밑줄, 하이픈" onChange={e => setName(e.target.value)} /></label>
        <label>출력 담당자<input maxLength={100} value={actor} onChange={e => setActor(e.target.value)} /></label>
        <p>전달용 ZIP과 내부 검토 기록이 별도로 저장됩니다. 출력 직전에 권리와 채택 상태를 다시 검사합니다.</p>
        {duplicate && <p className="danger">파일 이름이 중복됩니다.</p>}
        {name && !validName(name) && <p className="danger">묶음 이름의 예약어와 특수 문자를 확인하세요.</p>}
        {items.length > 100 && <p className="danger">한 번에 100개까지 납품할 수 있습니다.</p>}
        {(error || reportError) && <p role="alert" className="danger">{error || reportError}</p>}
        <button className="primary" disabled={!ready} onClick={deliver}>
          {busy ? <LoaderCircle className="spin" /> : <FileArchive />}납품 ZIP 만들기
        </button>
        {output && <p role="status" className="ok">저장 완료{"\n"}{output}</p>}
      </section>
    </div>
    <section className="panel padded stack">
      {job && item ? <div className="stack" key={job.id}>
        <header className="row">
          <h2>{jobName(job)} <small>{job.width} × {job.height}px</small></h2>
          <button className="text-link" onClick={() => open(job)}>검수·권리 기록</button>
        </header>
        {job.latestReviewStatus !== "approved" && <p className="danger">채택이 해제되었습니다. 선택에서 제외하세요.</p>}
        {reports[active] ? <Blockers rights={reports[active]} /> : <p>권리 확인 중…</p>}
        <Editor item={{ ...item, ...prepareItem(item, maskReports) }} {...{ job, patch, projectId, loading, reportMask }} />
      </div> : <div className="placeholder"><FileArchive /><p>왼쪽 목록에서 납품할 이미지를 선택하세요.</p></div>}
    </section>
  </fieldset>;
}
