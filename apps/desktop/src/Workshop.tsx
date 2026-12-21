import { useEffect, useMemo, useState } from "react";
import {
  ArrowRight, Check, ChevronDown, Dices, FileText, Layers3, ListChecks, LoaderCircle,
  Mountain, Palette, ScanFace, Settings2, Sparkles, TestTube2, UserRound,
} from "lucide-react";
import { api, type Batch, type Combo, type Job, type Kind, type Project } from "./api";
import { ArtDirection } from "./ArtDirection";
import { expressionViews, isPortraitView, isTrashed, rearView, updateReference } from "./plan";
import { PortraitFrame } from "./PortraitFrame";
import { RearPatches } from "./RearPatches";
import { buildBatch, editSamples, kinds, randomSeed, samples, stylePrompt, variantName, variants, type Draft } from "./plan";
import { ReferencePicker } from "./ReferencePicker";
import { useImage } from "./useImage";
import { Planner } from "./Planner";

interface WorkshopProps {
  project: Project;
  jobs: Job[];
  draft: Draft;
  setDraft: (draft: Draft) => void;
  switchKind: (kind: Kind) => void;
  ready: boolean;
  paused: boolean;
  busy: boolean;
  settings: () => void;
  onSubmit: (batch: Batch) => void;
  onAutomatic?: (referenceId: string, seed: string) => void;
}

const presets = [
  [832, 1216, "전신"], [1024, 1024, "정방형"], [1280, 720, "가로형"], [512, 512, "소형"],
] as const;

function usePreview(projectId: string, draft: Draft, blocked: string) {
  const batch = useMemo(() => blocked || buildBatch(draft), [draft, blocked]);
  const [result, set] = useState<{ batch: Batch; combos: Combo[]; error?: string }>();
  useEffect(() => {
    if (typeof batch === "string") return;
    let active = true;
    const timer = window.setTimeout(() => {
      api.preview(projectId, batch).then(combos => {
        if (active) set({ batch, combos });
      }).catch(error => {
        if (active) set({ batch, combos: [], error: String(error) });
      });
    }, 140);
    return () => { active = false; clearTimeout(timer); };
  }, [batch, projectId]);
  // A changed prompt, selection or seed invalidates the last preview immediately.
  if (typeof batch === "string") return { message: batch, combos: [] };
  if (result?.batch !== batch) return { message: "조합 계산 중…", combos: [] };
  return { batch, message: result.error, combos: result.combos };
}

export function Workshop({ project, jobs, draft, setDraft, switchKind, busy, ready, paused, settings, onSubmit, onAutomatic }: WorkshopProps) {
  const { kind, width, height, views, seed, prompt, count, excluded, mode, referenceId } = draft;
  const [file, pick] = useState<File>();
  const reference = useImage(project.id, referenceId, "reference");
  const parent = jobs.find(j => j.id === (draft.revisionOf || draft.parentJobId));
  const source = jobs.find(j => j.id === draft.parentJobId);
  const editingCharacter = kind === "character" && !!referenceId;
  const portrait = editingCharacter && views.some(isPortraitView);
  const removed = jobs.some(job => (job.id === draft.revisionOf || job.id === draft.parentJobId) && isTrashed(job));
  const blocked = removed ? "휴지통에 있는 기준본 또는 수정 대상입니다. 복원하거나 연결을 해제하세요."
    : portrait && draft.portraitCrop === undefined ? reference.error || "얼굴 참조 영역을 확인하고 있습니다." : "";
  const { combos, batch, message } = usePreview(project.id, draft, blocked);
  const selected = combos.filter(combo => combo.selected);
  const [customSize, setCustomSize] = useState(false);
  const preset = presets.findIndex(([w, h]) => w === width && h === height);
  const style = stylePrompt(project.style);
  const previous = project.version !== draft.version;
  const real = mode === "real";
  const patch = (values: Partial<Draft>) => {
    const next = { ...draft, ...values };
    if (!next.portraitCrop || next.width !== next.height || !next.views.some(isPortraitView)) delete next.faceMask;
    if (next.mirrorRear === false || !next.views.includes(rearView)) delete next.rearPatches;
    setDraft(next);
  };
  const sideAndRear = variants.character.slice(2, 4).map(([, view]) => view);
  const fullSize: [number, number] = source ? [source.width, source.height] : [832, 1216];
  const selectViews = (values: string[], size?: [number,number]) => {
    if (size) setCustomSize(false);
    patch({ views: values, excluded: [],
      ...(size ? { width: size[0], height: size[1] } : {}),
      ...(editingCharacter && !prompt.trim() && values.some(view => isPortraitView(view) ||
        variants.character.slice(1, 4).some(([, text]) => text === view)) ? { prompt: editSamples.character } : {}),
    });
  };

  return <fieldset className="two-col workshop" disabled={busy}>
    <div className="panel editor">
      <div className="segmented large">
        {([["character", UserRound], ["background", Mountain]] as const).map(([value, Icon]) =>
          <button key={value} aria-pressed={kind === value} onClick={() => switchKind(value)}>
            <Icon />{kinds[value]}
          </button>)}
      </div>
      <ReferencePicker projectId={project.id} selected={referenceId} image={reference} file={file} pick={pick}
        onSelect={ref => setDraft(updateReference(draft, parent, jobs.find(j => j.id === ref?.parentJobId), ref))} />
      <ArtDirection draft={draft} parent={parent} patch={patch} />
      {editingCharacter && referenceId && onAutomatic && !draft.revisionOf && <section>
        <button className="outline full" disabled={!real || !ready || !reference.src || !!file || removed || !/^\d{1,20}$/.test(seed)}
          onClick={() => onAutomatic(referenceId, seed)}><Sparkles />기준본 자동 제작 · 6장</button>
        <p>실제 생성에서 단색 배경의 정면 전신을 분석합니다. 현재 기준본과 시작 시드로 3면도와 표정 3종을 등록합니다. 기초 검사에서 미달한 컷만 다른 시드로 한 번 더 생성합니다(최대 12장). 수동 편집 문구와 영역 설정은 적용하지 않습니다.</p>
      </section>}
      <section>
        <div className="row">
          <label htmlFor="prompt">{referenceId ? "편집 프롬프트" : "프롬프트"} <small>영문 권장</small></label>
          <Planner projectId={project.id} draft={draft} previousVersion={previous} apply={patch} />
          <button className="text-link" onClick={() => patch({
            prompt: referenceId ? editSamples[kind] : samples[kind], trendIds: [], sourcePrompt: undefined,
          })} disabled={!!prompt.trim()}>
            <FileText />예시 입력
          </button>
        </div>
        <textarea id="prompt" value={prompt} onChange={e => patch({ prompt: e.target.value, sourcePrompt: undefined })}
          placeholder={referenceId ? "참조 이미지에서 유지할 요소와 바꾸고 싶은 부분을 적어 주세요." :
            kind === "character" ? "외형과 의상, 장비, 구도를 구체적으로 적어 주세요." : "장소와 시점, 전경과 원경, 플레이 영역을 적어 주세요."} />
        <div className="row">
          {previous
            ? <button className="text-link warn" onClick={() => patch({ version: project.version })}>
              <Layers3 />스타일 v{draft.version} 사용 중 · v{project.version}으로 변경
            </button>
            : <button className="text-link" title={style || "프로젝트 설정에서 아트 스타일을 입력하세요."}
              disabled={!style || prompt.includes(style)}
              onClick={() => patch({
                prompt: [prompt.trim(), style].filter(Boolean).join("\n"),
                sourcePrompt: draft.sourcePrompt === undefined ? undefined : [draft.sourcePrompt, style].filter(Boolean).join("\n"),
              })}>
              <Palette />스타일 v{project.version} 문구 추가
            </button>}
          <small>{[...prompt].length.toLocaleString()} / 4,000</small>
        </div>
      </section>
      <section>
        <div className="row turnaround-actions">
          <label>{kind === "character" ? "시점과 표정" : "시간대와 날씨"} <small>복수 선택</small></label>
          {kind === "character" && <div className="flex">
            <button className="text-link" title="기준본의 전신 크기로 정면·왼쪽 측면·후면 선택"
              onClick={() => selectViews([variants.character[1][1], ...sideAndRear], editingCharacter ? fullSize : undefined)}>
              <ScanFace />3면도 선택
            </button>
            {editingCharacter && <button className="text-link" title="정면 기준본은 그대로 쓰고 왼쪽 측면과 후면만 생성"
              onClick={() => selectViews(sideAndRear, fullSize)}>측면·후면만</button>}
            <button className="text-link" title="1024 × 1024 · 미소, 놀람, 찡그림"
              onClick={() => selectViews(expressionViews, [1024, 1024])}>표정 3종</button>
          </div>}
        </div>
        <div className="choices">
          {variants[kind].map(([label, view]) => {
            const active = views.includes(view);
            return <button className="chip" key={view} title={view || "추가 문구 없음"} aria-pressed={active}
              onClick={() => selectViews(active ? views.filter(v => view !== v) : [...views, view])}>
              {active && <Check />}{label}
            </button>;
          })}
        </div>
        <p>{editingCharacter && views.length === 2 && sideAndRear.every(view => views.includes(view))
          ? "정면은 기준본을 그대로 사용하세요. 왼쪽 측면과 후면만 새로 생성합니다."
          : referenceId ? "모든 변형에 같은 참조 이미지를 사용합니다." : "변형별 문구를 프롬프트에 덧붙여 개별 생성합니다."}</p>
        {editingCharacter && views.includes(rearView) && <div className="turnaround-note">
          <label className="flex"><input type="checkbox" checked={draft.mirrorRear ?? true}
            onChange={e => patch({ mirrorRear: e.target.checked })} />후면용 정면 참조 좌우 반전</label>
          <p>정면 기준본에서만 켜세요. 왼쪽 허리 장비는 정면에서 화면 오른쪽, 후면에서 화면 왼쪽입니다. 검수에서 위치를 확인하세요.</p>
          {draft.mirrorRear !== false && reference.src && <RearPatches key={referenceId} src={reference.src}
            width={width} height={height} patches={draft.rearPatches} change={rearPatches => patch({ rearPatches })} />}
        </div>}
        {portrait && reference.src && <PortraitFrame key={referenceId} src={reference.src} crop={draft.portraitCrop}
          change={portraitCrop => patch({ portraitCrop })} square={width === height} mask={draft.faceMask}
          setMask={faceMask => patch({ faceMask })} />}
      </section>
      <section className="generation-fields">
        <label>생성 크기
          <select value={customSize ? -1 : preset} onChange={e => {
            const index = Number(e.target.value);
            setCustomSize(index < 0);
            if (index >= 0) patch({ width: presets[index][0], height: presets[index][1] });
          }}>
            {presets.map(([w, h, title], index) => <option key={w} value={index}>{title} · {w} × {h}</option>)}
            <option value={-1}>직접 입력</option>
          </select>
        </label>
        <label>시작 시드
          <span className="input-action">
            <input inputMode="numeric" value={seed} onChange={e => patch({ seed: e.target.value, excluded: [] })} />
            <button title="무작위 시드" aria-label="무작위 시드" onClick={() => patch({ seed: randomSeed(), excluded: [] })}><Dices /></button>
          </span>
        </label>
        <label>시드 수<input type="number" min="1" max="100" value={count || ""}
          onChange={e => patch({ count: Number(e.target.value), excluded: [] })} /></label>
        {(customSize || preset < 0) && <div className="form-grid span">
          <label>가로(px)<input type="number" step={16} value={width || ""} onChange={e => patch({ width: Number(e.target.value) })} /></label>
          <label>세로(px)<input type="number" step={16} value={height || ""} onChange={e => patch({ height: Number(e.target.value) })} /></label>
        </div>}
      </section>
    </div>
    <div className="panel preview">
      <header className="row">
        <h2 className="flex"><ListChecks />조합 미리보기</h2>
        <span className="tag accent">{views.length} 변형 × {count} 시드</span>
      </header>
      {message ? <div className="placeholder">
        <Layers3 /><strong>조합 대기 중</strong><p>{message}</p>
      </div> : <div className="combo-list">
        <div className="row summary-row">
          <label className="flex"><input type="checkbox" checked={selected.length === combos.length}
            ref={node => { if (node) node.indeterminate = selected.length > 0 && selected.length !== combos.length; }}
            onChange={e => patch({ excluded: e.target.checked ? [] : combos.map(c => c.index) })} />전체 선택</label>
          <small>{selected.length} / {combos.length}건</small>
        </div>
        {combos.map(combo => <div key={combo.index} className={`combo ${combo.selected ? "" : "muted"}`}>
          <label className="flex">
            <input type="checkbox" checked={combo.selected} onChange={e => patch({
              excluded: e.target.checked ? excluded.filter(i => i !== combo.index) : [...excluded, combo.index],
            })} />
            {variantName(kind, combo.view)} <code>{combo.seed}</code>
          </label>
          <details><summary title="최종 프롬프트 확인" aria-label="최종 프롬프트 확인"><ChevronDown /></summary>
            <p lang="en">{combo.prompt}</p></details>
        </div>)}
      </div>}
      <footer>
        <div className="segmented">
          <button aria-pressed={!real} onClick={() => patch({ mode: "simulation" })}><TestTube2 />시뮬레이션</button>
          <button aria-pressed={real} onClick={() => patch({ mode: "real" })}><Sparkles />실제 생성</button>
        </div>
        {real && !ready ? <button className="warn text-link" onClick={settings}>
          <Settings2 />{referenceId ? "참조 편집" : "실제 생성"} 전 환경 점검 필요 <ArrowRight />
        </button> : <p>{real ? `FLUX.2 Klein 4B · ${width} × ${height}px · 순차 생성` : "대기열만 시험합니다. 이미지는 생성되지 않습니다."}</p>}
        {paused && <p className="warn">대기열이 일시정지 상태입니다.</p>}
        <button className="primary full" onClick={() => batch && onSubmit(batch)}
          disabled={!!file || (!!referenceId && !reference.src) || !batch || !selected.length || (real && !ready)}>
          {busy ? <LoaderCircle className="spin" /> : <ArrowRight />}
          {selected.length}건 {real ? referenceId ? "참조 편집 요청" : "생성 요청" : "시뮬레이션 시작"}
        </button>
      </footer>
    </div>
  </fieldset>;
}
