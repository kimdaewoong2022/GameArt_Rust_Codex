import { useEffect, useState } from "react";
import { BadgeCheck, LoaderCircle, ShieldAlert } from "lucide-react";
import { api, type Decision, type Rights, type RightsInput } from "./api";
import { timestamp } from "./plan";

const statusLabels = { approved: "허용", restricted: "제한", revoked: "철회" };
const scopes = { internal: "내부 사용", delivery: "상업용 납품" };

function Entry({ row }: { row: Decision }) {
  return <details className="review">
    <summary>{scopes[row.scope]} · {statusLabels[row.status]} · {timestamp(row.createdAt)}</summary>
    <p>{row.actor} · {row.expiresAt ? row.expiresAt + "까지 (UTC)" : "만료일 없음"}</p>
    <p>출처 · {row.origin}</p><p>검토 근거 · {row.evidence}</p>
    {row.attribution && <p>저작자 표시 · {row.attribution}</p>}
  </details>;
}

function RecordForm({ source, scope, save, busy }: {
  source: Rights["sources"][number];
  scope: RightsInput["scope"];
  save: (input: RightsInput) => void;
  busy: boolean;
}) {
  const latest = source.history[0];
  return <form className="stack" onSubmit={e => {
    e.preventDefault();
    const values = new FormData(e.currentTarget);
    const text = (field: string) => String(values.get(field) ?? "").trim();
    if (busy || !text("status")) return;
    save({
      key: source.key, scope, status: text("status") as RightsInput["status"], actor: text("actor"),
      origin: text("origin"), evidence: text("evidence"), attribution: text("attribution"),
      expiresAt: text("expires") || null,
    });
  }}>
    <p>최근 판정 · {latest ? scopes[latest.scope] + " / " + statusLabels[latest.status] + " / " + latest.actor : "기록 없음"}</p>
    <label>새 판정<select required name="status" defaultValue="">
      <option value="" disabled>선택하세요</option>
      {Object.entries(statusLabels).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
    </select></label>
    <label>판정자<input name="actor" required maxLength={100} pattern=".*\S.*" /></label>
    <label>출처<input name="origin" required defaultValue={latest?.origin ?? ""} pattern=".*\S.*" placeholder="공식 주소 또는 계약서 번호" /></label>
    <label>검토 근거<textarea name="evidence" required maxLength={4000} placeholder="용도, 허용 근거와 제한, 변경 사유" /></label>
    <label>만료일 · 선택 사항 (UTC)<input type="date" name="expires" defaultValue={latest?.expiresAt ?? ""} /></label>
    <label>저작자 표시 문구 · 선택 사항<input name="attribution" defaultValue={latest?.attribution ?? ""} /></label>
    <p>가장 최근 판정이 같은 출처를 사용한 작업과 파생본에 적용됩니다. 내부 사용으로 새로 기록하면 상업용 납품은 보류됩니다.</p>
    <button className="primary" disabled={busy}>권리 판정 기록</button>
  </form>;
}

export function Blockers({ rights }: { rights: Rights }) {
  return rights.blockers.length ?
    <div className="blockers">
      <strong className="warn flex"><ShieldAlert />납품 보류 · {rights.blockers.length}건</strong>
      <ul>{rights.blockers.map((reason, i) => <li key={i}>{reason}</li>)}</ul>
    </div> : <p className="ok flex"><BadgeCheck />등록된 권리 검토 기준을 충족했습니다.</p>;
}

type Target = { jobId: string; digest?: never } | { jobId?: never; digest: string };

export function RightsPanel({ projectId, jobId, digest, changed, operating, reportMask }: Target & {
  projectId: string;
  reportMask?: (digest: string, report?: Rights) => void;
  changed?: () => void;
  operating?: (value: boolean) => void;
}) {
  const [rights, setRights] = useState<Rights>();
  const [key, select] = useState("");
  const [scope, setScope] = useState<RightsInput["scope"]>("delivery");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  useEffect(() => {
    let active = true;
    if (digest) reportMask?.(digest);
    const request = digest !== undefined ? api.maskRights(projectId, digest) : api.rights(projectId, jobId);
    request.then(report => {
      if (!active) return;
      setRights(report); select(report.sources[0]?.key ?? "");
      if (digest) reportMask?.(digest, report);
    }).catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [projectId, jobId, digest, reportMask]);
  const source = rights?.sources.find(item => item.key === key);
  async function save(input: RightsInput) {
    setBusy(true); operating?.(true); setError(""); setNotice("");
    try {
      if (digest) reportMask?.(digest);
      const next = digest !== undefined ? await api.recordMask(projectId, input) : await api.record(projectId, jobId, input);
      setRights(next);
      if (digest) reportMask?.(digest, next);
      changed?.();
      setNotice("새 검토 이력을 저장했습니다.");
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); operating?.(false); }
  }
  return <fieldset className="stack rights" disabled={busy}>
    {rights && <Blockers rights={rights} />}
    {(busy || (!rights && !error)) && <LoaderCircle className="spin" />}
    {digest && <small>마스크 SHA-256 · {digest}</small>}
    {rights && !digest && <label>검토할 출처
      <select value={key} onChange={e => { select(e.target.value); setNotice(""); setError(""); }}>
        {rights.sources.map(item => <option key={item.key} value={item.key}>
          {item.label} · {item.history[0] ? scopes[item.history[0].scope] + " " + statusLabels[item.history[0].status] : "미검토"}
        </option>)}
      </select>
      <small>{key}</small>
    </label>}
    <div className="segmented">
      {(["delivery", "internal"] as const).map(value => <button key={value} aria-pressed={scope === value}
        onClick={() => { setScope(value); setNotice(""); setError(""); }}>{scopes[value]}</button>)}
    </div>
    {notice && <p role="status" className="ok">{notice}</p>}
    {error && <p role="alert" className="danger">{error}</p>}
    {source && <>
      <RecordForm key={key + scope + source.history.length} source={source} scope={scope} busy={busy} save={save} />
      {source.history.length > 0 && <h3>출처별 판정 이력</h3>}
      {source.history.map((row, i) => <Entry key={i} row={row} />)}
    </>}
  </fieldset>;
}
