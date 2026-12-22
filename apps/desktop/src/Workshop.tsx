import { useEffect, useMemo, useState } from "react";
import {
  ArrowRight, Check, ChevronDown, Dices, FileText, Layers3, ListChecks, LoaderCircle,
  Mountain, Palette, ScanFace, Settings2, Sparkles, TestTube2, UserRound,
} from "lucide-react";
import { api, type Batch, type Combo, type Job, type Kind, type Project } from "./api";
import { ArtDirection } from "./ArtDirection";
import { IdentityEditor, identitySource, identityWarning } from "./IdentityEditor";
import { activeLocks, contentSamples, identitySamples, identityViewName, styledIdentitySamples } from "./plan";
import { expressionViews, isPortraitView, isTrashed, rearView, updateReference } from "./plan";
import { PortraitFrame } from "./PortraitFrame";
import { RearPatches } from "./RearPatches";
import { buildBatch, editSamples, kinds, memoryDraft, presetsFor, randomSeed, samples, stylePrompt, variantName, variants, type Draft } from "./plan";
import { ReferencePicker, useReferences, useStyleImages } from "./ReferencePicker";
import { useImage } from "./useImage";
import { Planner } from "./Planner";
import { PromptEditor } from "./prompt/PromptEditor";
import { applyProjectVersion, needsPromptReview, styleWarning, techniqueName } from "./prompt/compose";

interface WorkshopProps {
  project: Project;
  jobs: Job[];
  draft: Draft;
  setDraft: (draft: Draft) => void;
  switchKind: (kind: Kind) => void;
  ready: boolean;
  editReady?: boolean;
  paused: boolean;
  busy: boolean;
  settings: () => void;
  onSubmit: (batch: Batch) => void;
  onAutomatic?: (referenceId: string, seed: string) => void;
}

// An old job must show the same style and genre the engine will use for its
// preview. Avoid loading any history in the common case of a new draft.
function useDraftRevision(project: Project, version: number) {
  const [stored, setStored] = useState<Project>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (version === project.version) return;
    let active = true;
    setError("");
    api.history(project.id).then(history => {
      if (!active) return;
      const match = history.find(p => p.version === version);
      if (match) setStored(match);
      else setError(`스타일 v${version}이 없습니다.`);
    }).catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [project.id, project.version, version, attempt]);
  const revision = project.version === version ? project :
    stored?.id === project.id && stored.version === version ? stored : undefined;
  return { revision, error, retry: () => setAttempt(n => n + 1) };
}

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

export function Workshop({ project, jobs, draft, setDraft, switchKind, busy, ready: textReady, editReady, paused, settings, onSubmit, onAutomatic }: WorkshopProps) {
  const { kind, width, height, views, seed, prompt, count, excluded, mode, referenceId, identity } = draft;
  const [file, pick] = useState<File>();
  const [basis, setBasis] = useState<ReturnType<typeof identitySource>>();
  const reference = useImage(project.id, referenceId, "reference");
  const source = jobs.find(j => j.id === draft.parentJobId);
  const revisionJob = jobs.find(j => j.id === draft.revisionOf);
  const parent = revisionJob ? { ...revisionJob, locks: { ...source?.locks, ...revisionJob.locks } } : source;
  const effective = useMemo(() => {
    const current = parent?.locks ? { ...draft, locks: { ...draft.locks, ...parent.locks } } : draft;
    return identity ? { ...current, locks: activeLocks(current) } : current;
  }, [draft, identity, parent?.locks]);
  const editingCharacter = kind === "character" && !!referenceId;
  const portrait = editingCharacter && !identity && views.some(isPortraitView);
  const removed = jobs.some(job => (job.id === draft.revisionOf || job.id === draft.parentJobId) && isTrashed(job));
  const blocked = removed ? "휴지통에 있는 기준본 또는 수정 대상입니다. 복원하거나 연결을 해제하세요."
    : portrait && draft.portraitCrop === undefined ? reference.error || "얼굴 참조 영역을 확인하고 있습니다." : "";
  const { combos, batch, message } = usePreview(project.id, draft, blocked);
  const selected = combos.filter(combo => combo.selected);
  const [customSize, setCustomSize] = useState(false);
  const low = !!draft.lowMemory;
  const presets = presetsFor(low);
  const [bodyWidth, bodyHeight] = presets[0];
  const faceSize = presets[1][0];
  const preset = presets.findIndex(([w, h]) => w === width && h === height);
  const { revision, error: revisionError, retry } = useDraftRevision(project, draft.version);
  const style = draft.projectStyle ? revision?.style : undefined;
  const styleId = style?.styleReferenceId;
  const library = useReferences(project.id);
  const styleImages = useStyleImages(project.id, style);
  const usesImage = referenceId || styleId;
  const ready = usesImage ? editReady : textReady;
  const waitingForStyle = !!draft.projectStyle && (!revision || !styleImages.ready);
  const fixed = styleId || (kind === "character" ? style?.technique : style?.lighting.trim());
  const editSample = fixed ? contentSamples[kind] : editSamples[kind];
  const instructions = styleId ? styledIdentitySamples : identitySamples;
  const summary = style && stylePrompt(style);
  const warning = styleWarning(prompt, style);
  const conflict = identityWarning(draft);
  const sample = identity?.mode === "pose" && views.includes("") ? "Raise one hand in a friendly wave."
    : identity?.mode === "expression" && views.includes("") ? "Give the character a playful wink and a smile."
    : identity ? instructions[identity.mode] : undefined;
  const previous = project.version !== draft.version;
  const real = mode === "real";
  const patch = (values: Partial<Draft>) => {
    const next = { ...draft, ...values };
    if (!next.portraitCrop || next.width !== next.height || !next.views.some(isPortraitView)) delete next.faceMask;
    if (next.mirrorRear === false || !next.views.includes(rearView)) delete next.rearPatches;
    setDraft(next);
  };
  const sideAndRear = variants.character.slice(2, 4).map(([, view]) => view);
  const fullSize: [number, number] = source && (!low || source.width * source.height < bodyWidth * bodyHeight ||
    Math.abs(source.width * bodyHeight / (source.height * bodyWidth) - 1) > .03)
    ? [source.width, source.height] : [bodyWidth, bodyHeight];
  const selectViews = (values: string[], size?: [number,number]) => {
    if (size) setCustomSize(false);
    patch({ views: values, excluded: [],
      ...(size ? { width: size[0], height: size[1] } : {}),
      ...(editingCharacter && !prompt.trim() && values.some(view => isPortraitView(view) ||
        variants.character.slice(1, 4).some(([, text]) => text === view)) ? { prompt: editSample } : {}),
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
      <ReferencePicker projectId={project.id} library={library} selected={referenceId} image={reference} file={file} pick={pick}
        applied={styleId ? { style, images: styleImages, version: draft.version } : undefined}
        pinned={!!identity} loaded={img => { if (editingCharacter && referenceId) setBasis(identitySource(referenceId, img)); }}
        onSelect={ref => setDraft(updateReference(draft, parent, jobs.find(j => j.id === ref?.parentJobId), ref))} />
      {editingCharacter && <IdentityEditor key={`${referenceId}-${draft.version}-${draft.projectStyle}`} draft={draft} jobs={jobs} src={reference.src}
        instructions={instructions}
        source={basis?.id === referenceId && reference.src ? basis : undefined} patch={patch} />}
      {kind === "character" && !referenceId && <p className="identity-tip">
        같은 인물의 포즈·표정·의상을 바꾸려면 정면 전신을 등록하거나 이미지 검수에서 채택한 기준본으로 파생 제작하세요.
      </p>}
      <ArtDirection draft={draft} parent={parent} patch={patch} />
      {editingCharacter && !identity && referenceId && onAutomatic && !draft.revisionOf && <section>
        <button className="outline full" disabled={!real || !ready || !reference.src || !!file || removed || waitingForStyle || !/^\d{1,20}$/.test(seed)}
          onClick={() => onAutomatic(referenceId, seed)}><Sparkles />기준본 자동 제작 · 6장</button>
        <p>실제 생성에서 단색 배경의 정면 전신을 분석합니다. 현재 기준본과 시작 시드로 3면도와 표정 3종을 등록합니다. 기초 검사에서 미달한 컷만 다른 시드로 한 번 더 생성합니다(최대 12장). 프로젝트 스타일 v{draft.version}을 적용하며 수동 편집 문구와 영역 설정은 적용하지 않습니다.</p>
      </section>}
      <section className="workshop-prompt">
        <div className="row">
          <label htmlFor="prompt">{referenceId ? "편집 프롬프트" : "프롬프트"} <small>영문 권장</small></label>
          {revision && <>
            <Planner projectId={project.id} draft={effective} style={style} apply={patch} />
            <PromptEditor projectId={project.id} draft={effective} genre={revision.genre} style={style} apply={patch} />
          </>}
        </div>
        {!revision ? revisionError ? <p className="warn">{revisionError} <button className="text-link" onClick={retry}>다시 조회</button></p>
          : <p>스타일 v{draft.version} 불러오는 중…</p>
          : summary || styleId ? <details className="project-style">
            <summary><Palette /><span>스타일 v{draft.version} 자동 적용 · {techniqueName(style?.technique) || (styleId ? "기준 화풍 이미지" : "프로젝트 설정")}</span><ChevronDown /></summary>
            {summary && <p>{summary}</p>}
            <p>{style?.useStyleSwatches ? "두 기준 그림에서 추출한 조각을 참고합니다. 팔레트 보정을 켜면 두 원본의 색을 사용합니다."
              : styleId ? "실제 생성 시 기준 화풍 이미지를 함께 보냅니다. 이미지의 인물과 구도가 결과에 섞이는지 확인하세요."
              : "본문에 적지 않아도 조합 미리보기와 생성 요청에 반영됩니다."}</p>
          </details> : <small>{draft.projectStyle ? `스타일 v${draft.version} · 프로젝트 설정에서 공통 화풍을 선택하세요.`
            : `스타일 v${draft.version} · 기존 작업의 수동 문구 유지`}</small>}
        {source && source.version !== draft.version && <p className="warn">기준본은 스타일 v{source.version}입니다. 현재 초안과 화풍 차이를 확인하세요.</p>}
        {warning && <p className="warn" role="status">{warning}</p>}
        {conflict && <p className="warn" role="status">{conflict}</p>}
        {needsPromptReview(effective, style) && <p className="warn" role="status">
          작업 설정이 바뀌었습니다. 자동 편집기에서 새 설정에 맞는 문구를 확인하세요.
        </p>}
        <textarea id="prompt" value={prompt} onChange={e => patch({ prompt: e.target.value, sourcePrompt: undefined,
          promptSession: e.target.value.trim() ? draft.promptSession : undefined })}
          placeholder={sample ? sample : referenceId ? "참조 이미지에서 유지할 요소와 바꾸고 싶은 부분을 적어 주세요." :
            kind === "character" ? "직접 입력하거나 자동 편집기에서 장르, 성격, 장비와 능력치를 조합해 보세요." :
              "직접 입력하거나 자동 편집기에서 장소, 시점, 플레이 영역과 랜드마크를 조합해 보세요."} />
        <div className="row">
          <button className="text-link" onClick={() => patch({
            prompt: sample ?? (referenceId ? editSample : samples[kind]),
            trendIds: [], sourcePrompt: undefined, promptSession: undefined,
          })} disabled={!!prompt.trim()}>
            <FileText />예시 입력
          </button>
          {revision && (previous || !draft.projectStyle) && <button className="text-link warn"
            onClick={() => setDraft(applyProjectVersion(draft, revision.style, project))}>
            <Layers3 />스타일 v{project.version} 자동 적용으로 변경
          </button>}
          <small>{[...prompt].length.toLocaleString()} / 4,000</small>
        </div>
      </section>
      {!identity && <section>
        <div className="row turnaround-actions">
          <label>{kind === "character" ? "시점과 표정" : "시간대와 날씨"} <small>복수 선택</small></label>
          {kind === "character" && <div className="flex">
            <button className="text-link" title="기준본의 전신 크기로 정면·왼쪽 측면·후면 선택"
              onClick={() => selectViews([variants.character[1][1], ...sideAndRear], editingCharacter ? fullSize : undefined)}>
              <ScanFace />3면도 선택
            </button>
            {editingCharacter && <button className="text-link" title="정면 기준본은 그대로 쓰고 왼쪽 측면과 후면만 생성"
              onClick={() => selectViews(sideAndRear, fullSize)}>측면·후면만</button>}
            <button className="text-link" title={faceSize + " × " + faceSize + " · 미소, 놀람, 찡그림"}
              onClick={() => selectViews(expressionViews, [faceSize, faceSize])}>표정 3종</button>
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
      </section>}
      <section className="memory-mode">
        <div className="row">
          <strong>이 작업의 메모리 모드</strong>
          <div className="segmented" role="group" aria-label="작업 메모리 모드">
            {["표준", "저메모리"].map((name, i) =>
              <button key={name} aria-pressed={low === !!i} onClick={() => {
                setCustomSize(false); setDraft(memoryDraft(draft, !!i));
              }}>{name}</button>)}
          </div>
        </div>
        <p>전신 {bodyWidth}×{bodyHeight} · {identity ? "표정 변경도 전신으로 저장" : `표정 ${faceSize}×${faceSize}`} · 참조 전처리 {low ? "0.5" : "1"}MP</p>
        {low && <p>{preset < 0 ? "직접 입력한 크기를 유지합니다. " : ""}작은 장식과 눈·입 모양을 검수하세요. 서버의 메모리 옵션은 환경 점검에서 확인할 수 있습니다.</p>}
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
            {identity ? identityViewName(identity.mode, combo.view) : variantName(kind, combo.view)} <code>{combo.seed}</code>
          </label>
          <details><summary title="최종 프롬프트 확인" aria-label="최종 프롬프트 확인"><ChevronDown /></summary>
            <p lang="en">{combo.prompt}</p><small>최종 문구 {[...combo.prompt].length.toLocaleString()} / 4,000자</small></details>
        </div>)}
      </div>}
      <footer>
        <div className="segmented">
          <button aria-pressed={!real} onClick={() => patch({ mode: "simulation" })}><TestTube2 />시뮬레이션</button>
          <button aria-pressed={real} onClick={() => patch({ mode: "real" })}><Sparkles />실제 생성</button>
        </div>
        {real && !ready ? <button className="warn text-link" onClick={settings}>
          <Settings2 />{usesImage ? "참조 편집" : "실제 생성"} 전 환경 점검 필요 <ArrowRight />
        </button> : <p>{real ? `FLUX.2 Klein 4B · ${width} × ${height}px · 순차 생성` : "대기열만 시험합니다. 이미지는 생성되지 않습니다."}</p>}
        {paused && <p className="warn">대기열이 일시정지 상태입니다.</p>}
        <button className="primary full" onClick={() => batch && onSubmit(batch)}
          disabled={!!file || waitingForStyle || (!!referenceId && !reference.src) || !batch || !selected.length || (real && !ready)}>
          {busy ? <LoaderCircle className="spin" /> : <ArrowRight />}
          {selected.length}건 {real ? referenceId ? "참조 편집 요청" : styleId ? "화풍 참조 생성 요청" : "생성 요청" : "시뮬레이션 시작"}
        </button>
      </footer>
    </div>
  </fieldset>;
}
