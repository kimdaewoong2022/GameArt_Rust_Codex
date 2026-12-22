import * as Dialog from "@radix-ui/react-dialog";
import { useEffect, useState } from "react";
import { BookOpenText, Check, LoaderCircle, Plus, RefreshCw, WandSparkles, X } from "lucide-react";
import { api, type Brief, type Plan, type Style, type Trend, type TrendInput } from "./api";
import { timestamp, type Draft } from "./plan";
import { styleWarning } from "./prompt/compose";
import "./planner.css";

interface PlannerProps {
  projectId: string;
  draft: Draft;
  style?: Style;
  apply: (patch: Partial<Draft>) => void;
}

export function Planner(props: PlannerProps) {
  const [open, setOpen] = useState(false);
  return <Dialog.Root open={open} onOpenChange={setOpen}>
    <Dialog.Trigger asChild>
      <button className="text-link"><BookOpenText />기획·트렌드 {props.draft.trendIds?.length || ""}</button>
    </Dialog.Trigger>
    {open && <PlanningDialog {...props} apply={values => { props.apply(values); setOpen(false); }} />}
  </Dialog.Root>;
}

function RegisterTrend({ save }: { save: (input: TrendInput) => void }) {
  return <form className="stack register" onSubmit={event => {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const get = (name: string) => String(form.get(name) ?? "").trim();
    save({
      url: get("url"), publishedAt: get("publishedAt") || null, summary: get("summary"),
      features: get("features"), usage: get("usage"), evidence: get("evidence"),
    });
  }}>
    <label>출처 URL<input type="url" name="url" required placeholder="https://" /></label>
    <label>발행일 · 미상일 때는 비워 두세요<input type="date" name="publishedAt" /></label>
    <label>자료 요약<input name="summary" required maxLength={4000} /></label>
    <label>관찰한 특성<input name="features" required maxLength={4000} placeholder="예) layered paper texture" /></label>
    <label>용도<input name="usage" required maxLength={4000} /></label>
    <label>사용 근거<input name="evidence" required maxLength={4000} /></label>
    <button className="outline"><Plus />자료 등록</button>
    <p>주소와 작성한 내용만 저장합니다. 원문과 이미지는 다운로드하지 않습니다.</p>
  </form>;
}

export function recent(trend: Trend, now = Date.now()) {
  if (!trend.publishedAt) return false;
  const age = now - Date.parse(trend.publishedAt + "T00:00:00");
  return age >= 0 && age < 90 * 86400000;
}

// For a restored job we know the exact text, but the editable draft's history
// is gone. Remove only whole, previously selected feature lines.
export function sourceText(draft: Draft, trends: Trend[]) {
  if (draft.sourcePrompt !== undefined) return draft.sourcePrompt;
  let text = "\n" + draft.prompt + "\n";
  for (const trend of trends) {
    if (!draft.trendIds?.includes(trend.id)) continue;
    const block = "\n" + trend.features + "\n";
    const position = text.lastIndexOf(block);
    if (position >= 0) text = text.slice(0, position) + text.slice(position + block.length - 1);
  }
  return text.trim();
}

function PlanningDialog({ projectId, draft, style, apply }: PlannerProps) {
  const [trends, setTrends] = useState<Trend[]>();
  const [creating, setCreating] = useState(false);
  const [filter, setFilter] = useState<"recent" | "all">("recent");
  const [models, setModels] = useState<string[]>([]);
  const [brief, setBrief] = useState<Brief>({
    version: draft.version, projectStyle: !!draft.projectStyle,
    modelId: "", brief: "", locked: Object.entries(draft.locks ?? {}).map(([key, value]) => key + "=" + value).join("\n"),
    changes: "", trendIds: draft.trendIds ?? [],
  });
  const [plan, setPlan] = useState<Plan>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [selectionChanged, setChanged] = useState(false);
  const edit = (changes: Partial<Brief>) => {
    setBrief({ ...brief, ...changes });
    setPlan(undefined); setError("");
    if (changes.trendIds) setChanged(true);
  };
  const act = async (task: () => Promise<void>) => {
    setBusy(true); setError("");
    try { await task(); } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  };
  useEffect(() => {
    let active = true;
    api.trends(projectId).then(rows => { if (active) setTrends(rows); })
      .catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [projectId]);

  const selected = (trends ?? []).filter(t => brief.trendIds.includes(t.id));
  const sourcePrompt = sourceText(draft, trends ?? []);
  const manual = selectionChanged ? [sourcePrompt.trim(), ...selected.map(t => t.features)]
    .filter(Boolean).join("\n") : draft.prompt;
  const prompt = plan?.promptEn ?? manual;
  const warning = styleWarning(prompt, style);
  const invalid = !!plan?.conflicts.length || [...prompt].length > 4000 || selected.length !== brief.trendIds.length;
  const visible = (trends ?? []).filter(t => filter === "all" || recent(t) || brief.trendIds.includes(t.id));
  const modelRequest = () => act(async () => {
    const ids = await api.models();
    setModels(ids); edit({ modelId: ids[0] ?? "" });
    if (!ids.length) setError("사용 가능한 모델이 없습니다. 프롬프트를 직접 편집할 수 있습니다.");
  });

  return <Dialog.Portal>
    <Dialog.Overlay className="scrim" />
    <Dialog.Content className="planner panel" aria-describedby={undefined}>
      <header className="row">
        <Dialog.Title>기획·트렌드</Dialog.Title>
        <Dialog.Close aria-label="닫기" className="icon"><X /></Dialog.Close>
      </header>
      <fieldset disabled={busy} className="planner-body">
        <div className="stack">
          <div className="row">
            <h3>참고 자료 <small>{selected.length}개 선택</small></h3>
            <button className="text-link" onClick={() => setCreating(!creating)}>
              {creating ? "목록으로" : <><Plus />자료 추가</>}
            </button>
          </div>
          {creating ? <RegisterTrend save={input => void act(async () => {
            setTrends(await api.addTrend(projectId, input));
            setFilter("all"); setCreating(false);
          })} /> : <>
            <div className="segmented">
              <button aria-pressed={filter === "recent"} onClick={() => setFilter("recent")}>최근 90일·선택 자료</button>
              <button aria-pressed={filter === "all"} onClick={() => setFilter("all")}>전체 {trends?.length}</button>
            </div>
            {!visible.length && <p>표시할 자료가 없습니다. 발행일이 없거나 오래된 자료는 전체 목록에서 확인하세요.</p>}
            {visible.map(t => <article className="trend" key={t.id}>
              <label className="flex">
                <input type="checkbox" checked={brief.trendIds.includes(t.id)}
                  disabled={!brief.trendIds.includes(t.id) && selected.length >= 10}
                  onChange={e => edit({ trendIds: e.target.checked
                    ? [...brief.trendIds, t.id] : brief.trendIds.filter(id => id !== t.id) })} />
                {t.summary}
              </label>
              <p>{t.features}</p>
              <small>발행일 {t.publishedAt ?? "미상"} · 수집 {timestamp(t.collectedAt)}</small>
              <details><summary>출처 및 사용 근거</summary>
                <p>{t.url}</p><p>{t.usage}</p><p>{t.evidence}</p>
              </details>
            </article>)}
            <p>직접 적용하면 선택한 자료의 특성을 원래 문구에 추가합니다. 최대 10개까지 선택할 수 있습니다.</p>
          </>}
        </div>
        <div className="stack">
          <div className="row">
            <h3>한국어 기획 <small>LM Studio · 선택 사항</small></h3>
            <button className="text-link" onClick={modelRequest}><RefreshCw />모델 조회</button>
          </div>
          {draft.projectStyle && <p>선택한 스타일 v{draft.version}을 사용합니다. 설정한 항목은 작업실에서 자동 적용됩니다.</p>}
          {!!models.length && <select aria-label="사용할 모델" value={brief.modelId} onChange={e => edit({ modelId: e.target.value })}>
            {models.map(id => <option key={id}>{id}</option>)}
          </select>}
          {(draft.referenceId || style?.styleReferenceId) && <p>기획 모델에는 참조 이미지를 보내지 않습니다. 유지할 요소와 바꿀 부분을 글로 설명하세요.</p>}
          <label>장면 설명<textarea value={brief.brief} maxLength={4000} placeholder="예) 비를 피하는 등대지기의 전신"
            onChange={e => edit({ brief: e.target.value })} /></label>
          <div className="form-grid">
            <label>고정할 요소<textarea value={brief.locked} maxLength={4000} placeholder="예) 외투=초록색"
              onChange={e => edit({ locked: e.target.value })} /></label>
            <label>바꿀 요소<textarea value={brief.changes} maxLength={4000} placeholder="예) 표정=놀람"
              onChange={e => edit({ changes: e.target.value })} /></label>
          </div>
          <button className="outline" disabled={!brief.modelId || !brief.brief.trim()} onClick={() => void act(async () => {
            setPlan(undefined); setPlan(await api.plan(projectId, brief));
          })}><WandSparkles />모델로 영문 프롬프트 작성</button>
          <h3>적용 전</h3><p className="readable">{draft.prompt || "빈 프롬프트"}</p>
          <h3>{plan ? "모델 제안" : "자료 적용 후"}</h3>
          {plan && <>
            <p className="accent">{plan.summaryKo}</p>
            {plan.conflicts.map((msg, i) => <p key={i} className="warn">충돌 · {msg}</p>)}
            <small>선택한 자료 {selected.length}개 중 {plan.trendIds.length}개 반영</small>
          </>}
          <p className="readable">{prompt || "빈 프롬프트"}</p>
          {warning && <p className="warn" role="status">{warning}</p>}
          {[...prompt].length > 4000 && <p className="warn">4,000자 이하로 조정하세요.</p>}
        </div>
      </fieldset>
      <footer className="row">
        {busy ? <LoaderCircle className="spin" /> : error ? <p role="alert" className="danger">{error}</p> :
          <p>적용한 문구는 작업실에서 직접 편집할 수 있습니다.</p>}
        <button className="primary" disabled={busy || invalid || (!selectionChanged && !plan)}
          onClick={() => apply({ prompt, sourcePrompt, trendIds: plan?.trendIds ?? brief.trendIds })}>
          <Check />{plan ? "제안 적용" : "자료 선택 적용"}
        </button>
      </footer>
    </Dialog.Content>
  </Dialog.Portal>;
}
