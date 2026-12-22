import { useEffect, useRef, useState } from "react";
import { Check, Cpu, Lightbulb, LoaderCircle, RefreshCw, WandSparkles } from "lucide-react";
import { api, type IdeaRequest, type PromptIdea } from "../api";
import { kinds, type Draft } from "../plan";
import { choices } from "./catalog";
import { ideaConstraints, initialRecipe, MODEL_PICK, names, selectIdea, type Context, type Recipe } from "./compose";

const GPU_MODEL = "gameart-gpu-qwen3-4b";
const quickCounts = [2, 4, 6, 8];
export const ideaModelName = (id: string) => id === GPU_MODEL ? "Qwen3 4B · GPU 가속" : id;

interface IdeaProps {
  active: boolean;
  projectId: string;
  genre: string;
  draft: Draft;
  recipe: Recipe;
  context: Context;
  change: (recipe: Recipe) => void;
}

interface Round {
  id: number;
  request: IdeaRequest;
  candidates: PromptIdea[];
  seconds: number;
}

// Stay mounted when returning to the controls so both proposals can be compared.
// A completed request never edits the draft until the user picks a candidate.
export function IdeaPanel({ active, projectId, genre, draft, recipe, context, change }: IdeaProps) {
  const [models, setModels] = useState<string[]>();
  const [chosenModel, setChosenModel] = useState(recipe.idea?.modelId ?? "");
  const [count, setCount] = useState(recipe.idea?.count ?? 2);
  const nextId = useRef(0);
  const results = useRef<HTMLDivElement>(null);
  const [clearIdleCache, setClearIdleCache] = useState(false);
  const [topic, setTopic] = useState<string>();
  const [brief, setBrief] = useState(recipe.idea?.brief ?? "");
  const [rounds, setRounds] = useState<Round[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!active || models) return;
    let alive = true;
    api.models(true).then(ids => {
      if (!alive) return;
      setModels(ids);
      if (!ids.length) setError("사용할 모델이 없습니다. LM Studio에서 대화 모델을 불러와 주세요.");
    }).catch(() => {
      if (!alive) return;
      setModels([]);
      setError("LM Studio 서버에 연결할 수 없습니다. 서버 실행 여부와 환경 점검의 LM Studio 포트를 확인하세요.");
    });
    return () => { alive = false; };
  }, [active, models]);
  const latest = rounds[0]?.id;
  useEffect(() => {
    if (latest) results.current?.querySelector(".idea-choice")?.scrollIntoView?.({ block: "nearest" });
  }, [latest]);
  if (!active) return null;
  const modelId = [chosenModel, GPU_MODEL, "gameart-planner"].find(id => models?.includes(id)) ?? models?.[0] ?? "";
  const gpu = modelId === GPU_MODEL;
  const name = kinds[draft.kind];
  const selectedGenre = recipe.picks.genre === MODEL_PICK ? recipe.idea?.genre : choices.genre[recipe.picks.genre][0];
  const useProjectGenre = !recipe.idea && recipe.picks.genre === initialRecipe(genre, draft.kind).picks.genre;
  const value = topic ?? ((useProjectGenre && genre.trim()) || selectedGenre || "");
  const fixed = ideaConstraints(draft, recipe, context);
  const canSuggest = context.available.some(key => !recipe.pins.includes(key));
  const recent = [...new Set([...rounds.flatMap(round => round.candidates.map(item => item.title)),
    ...(recipe.idea?.avoid ?? [])])].slice(0, 8);
  const requestIdeas = async () => {
    const request: IdeaRequest = { modelId, count, genre: value.trim(), kind: draft.kind, version: draft.version,
      ...(gpu && clearIdleCache && { clearIdleCache: true }),
      ...(!draft.projectStyle && { projectStyle: false }), brief: brief.trim(), fixed, avoid: recent };
    setBusy(true); setError(""); setTopic(value);
    const started = performance.now();
    const id = ++nextId.current;
    let finished = false;
    let partial: PromptIdea[] = [];
    const show = (candidates: PromptIdea[]) => {
      const round = { id, request, candidates, seconds: (performance.now() - started) / 1000 };
      setRounds(prev => [round, ...prev.filter(item => item.id !== id)].slice(0, 4));
    };
    try {
      const candidates = await api.ideas(projectId, request, batch => {
        if (finished || !batch.length) return;
        partial = [...partial, ...batch];
        show(partial);
      });
      // The final reply contains every candidate, including the early batches.
      show(candidates);
    } catch (e) {
      setError((partial.length ? `요청한 ${count}개 중 ${partial.length}개를 받았습니다. ` : "") + String(e));
    } finally { finished = true; setBusy(false); }
  };
  const received = latest === nextId.current ? rounds[0].candidates.length : 0;
  const pinned = recipe.pins.filter(key => context.available.includes(key)).map(key => names[key]);
  return <div className="idea-panel">
    <div className="row">
      <h3 className="flex"><Cpu />LM Studio</h3>
      <button className="text-link" disabled={busy || !models} onClick={() => {
        setError(""); setModels(undefined); setClearIdleCache(false);
      }}><RefreshCw />모델 새로고침</button>
    </div>
    <select aria-label="로컬 기획 모델" disabled={busy || !models?.length} value={modelId}
      onChange={event => { setChosenModel(event.target.value); setClearIdleCache(false); }}>
      {!models?.length && <option value="">{models ? "연결된 모델 없음" : "모델 찾는 중…"}</option>}
      {models?.map(id => <option key={id} value={id}>{ideaModelName(id)}</option>)}
    </select>
    {gpu && <div className="idea-gpu">
      <p>요청할 때만 모델을 GPU에 불러오고 완료 후 해제합니다.</p>
      <label className="flex">
        <input type="checkbox" checked={clearIdleCache} disabled={busy}
          onChange={event => setClearIdleCache(event.target.checked)} />
        GPU 메모리가 부족할 때만 유휴 ComfyUI 모델 캐시 비우기
      </label>
      <small>이미지는 유지됩니다. 다음 이미지 생성 시 모델을 다시 불러옵니다.</small>
    </div>}
    <label>원하는 게임 장르
      <input value={value} maxLength={150} disabled={busy} placeholder="예) 조선 시대를 배경으로 한 시간 여행 추리극"
        onChange={e => setTopic(e.target.value)} />
    </label>
    {[...value.trim()].length > 150 && <p className="warn">장르를 150자 이하로 줄여 주세요.</p>}
    <label>세계관과 {name} 아이디어
      <textarea rows={3} maxLength={1000} value={brief} disabled={busy} onChange={e => setBrief(e.target.value)}
        placeholder={context.character ? "예) 기억을 수리하는 장인. 주머니 속에 작은 시계탑이 있어요."
          : "예) 과거와 현재가 서로 비치는 시장. 두 시대를 오가는 길을 보여 주세요."} />
    </label>
    <p>{pinned.length ? "핀으로 유지할 항목 · " + pinned.join(", ") : "직접 조합에서 핀으로 고정한 항목은 유지합니다."}</p>
    <div className="idea-count" role="group" aria-label="후보 수">
      <strong>후보 수</strong>
      <div className="segmented">
        {quickCounts.map(n => <button key={n} disabled={busy} aria-pressed={count === n}
          onClick={() => setCount(n)}>{n}개</button>)}
      </div>
      <select aria-label="후보 수 직접 선택" title="1~12개 중 직접 선택" value={count} disabled={busy}
        onChange={event => setCount(Number(event.target.value))}>
        {Array.from({ length: 12 }, (_, i) => <option key={i} value={i + 1}>{i + 1}개</option>)}
      </select>
    </div>
    <button className="primary full" disabled={busy || !models?.length || !modelId || !value.trim() ||
      [...value.trim()].length > 150 || !canSuggest} onClick={() => void requestIdeas()}>
      {busy ? <><LoaderCircle className="spin" />{name} 구상 중 · {received} / {count}개</> :
        <><WandSparkles />{rounds.length ? `새 후보 ${count}개 더 받기` : `${name} 후보 ${count}개 받기`}</>}
    </button>
    {!canSuggest && <p className="warn">직접 조합에서 핀을 하나 이상 해제해 주세요.</p>}
    {error && <p className="warn" role="alert">{error} 직접 조합은 계속 사용할 수 있습니다.</p>}
    {busy && <p role="status">{count > 2 && `${count}개 중 ${received}개 완료. `}{!gpu && "CPU에서는 1분 이상 걸릴 수 있습니다. "}직접 조합으로 이동해도 요청은 계속됩니다.</p>}
    {!rounds.length && <p className="idea-help"><Lightbulb />장르와 설명, 프로젝트 스타일, 고정 요소와 능력치를 이 PC의 모델에 전달합니다. 이미지와 작업실 프롬프트는 보내지 않습니다.</p>}
    {!!rounds.length && <div className="idea-results" ref={results}>
      <div className="row"><h3>후보 선택</h3><small>{busy && received
        ? `${received} / ${count}개 완료` : `생성 시간 ${rounds[0].seconds.toFixed(1)}초`}</small></div>
      <p>선택하면 미리보기에 반영됩니다. 직접 조합에서 각 항목을 바꿀 수 있습니다.</p>
      {rounds.map(({ id, request, candidates, seconds }, i) => <div className="idea-round" key={id}>
        {i > 0 && <small>이전 제안 · {request.genre} · {candidates.length}개 · {seconds.toFixed(1)}초</small>}
        {candidates.map(idea => {
          const selected = recipe.picks.genre === MODEL_PICK && recipe.idea?.title === idea.title;
          const labels = context.character ? [idea.fields.role, idea.fields.gear, idea.fields.signature]
            : [idea.fields.place, idea.fields.layout, idea.fields.landmark];
          return <button key={idea.title} className="outline idea-choice" aria-pressed={selected}
            onClick={() => change(selectIdea(recipe, context, idea, request, recent))}>
            <span><strong>{idea.title}</strong>
              <small>{[...labels, !context.reserved.style && idea.fields.style].flatMap(item => item ? [item.label] : []).join(" · ")}</small>
            </span>
            {selected && <Check />}
          </button>;
        })}
      </div>)}
    </div>}
  </div>;
}
