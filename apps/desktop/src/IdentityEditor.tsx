import { LockKeyhole, PersonStanding, Shirt, Smile } from "lucide-react";
import { useRef } from "react";
import type { Identity, Job, PortraitCrop } from "./api";
import { contentSamples, editSamples, expressionViews, identityModes, identitySamples, isTrashed, poseViews, presetsFor,
  styledIdentitySamples, variantName, type Draft } from "./plan";
import { initialHead, PortraitFrame } from "./PortraitFrame";
import { RearPatches } from "./RearPatches";

interface Source {
  id: string;
  width: number;
  height: number;
  face: PortraitCrop | null;
}

export function identitySource(id: string, image: HTMLImageElement): Source {
  return { id, width: image.naturalWidth, height: image.naturalHeight, face: initialHead(image) };
}

const compatible = (source: Source, w: number, h: number) =>
  Math.abs(w * source.height - h * source.width) * 100 <= h * source.width * 3;

// Imported art can have arbitrary dimensions. Find the nearest valid canvas at
// the current profile's target area without stretching or cutting off the face.
export function identitySize(source: Source, low: boolean) {
  const [w, h] = presetsFor(low)[0];
  const ratio = source.width / source.height;
  const ideal = Math.sqrt(w * h * ratio);
  let result: { width: number; height: number } | undefined;
  let best = Infinity;
  for (let width = 512; width <= 1536; width += 16) {
    const height = Math.max(512, Math.min(1536, Math.round(width / ratio / 16) * 16));
    if (!compatible(source, width, height) || width * height > 1572864) continue;
    const error = Math.abs(width - ideal) + Math.abs(height - ideal / ratio);
    if (error < best) {
      result = { width, height };
      best = error;
    }
  }
  return result;
}

// Leave free-form text intact. Only retire complete, superseded sample/editor
// instructions, keeping the artist's note and any surrounding manual lines.
function promptFor(draft: Draft, mode: Identity["mode"], fallback: string) {
  let prompt = draft.prompt.trim();
  const { block, recipe } = draft.promptSession ?? {};
  if (block && recipe && recipe.target !== (mode === "outfit" ? "outfit" : "keep")) {
    if (prompt === block) prompt = recipe.note.trim();
    else if (prompt.endsWith("\n" + block)) prompt = (prompt.slice(0, -block.length) + recipe.note).trim();
  }
  if (prompt === editSamples.character || prompt === contentSamples.character || prompt === styledIdentitySamples.pose ||
    Object.values(identitySamples).includes(prompt)) prompt = "";
  return prompt || fallback;
}

export function identityWarning(draft: Draft) {
  if (draft.identity?.mode === "outfit" && /\b(?:keep|preserve|retain)\b[^.!?\n]*\b(?:outfit|clothes|clothing|garments?)\b|(?:의상|옷)[^.!?\n]*유지/i.test(draft.prompt)) {
    return "기존 의상을 유지하라는 문구가 있습니다. 바꿀 옷과 남길 부분을 구분해 주세요.";
  }
  if (draft.identity && draft.identity.mode !== "outfit" && /\b(?:change|replace)\b[^.!?\n]*\b(?:outfit|clothes|clothing)\b|(?:의상|옷)[^.!?\n]*(?:변경|교체)/i.test(draft.prompt)) {
    return `${identityModes[draft.identity.mode]}에서는 기존 옷을 유지합니다. 옷을 바꾸려면 의상 기준본에서 의상 변경을 선택하세요.`;
  }
  return "";
}

interface IdentityEditorProps {
  instructions?: typeof identitySamples;
  draft: Draft;
  jobs: Job[];
  src: string;
  source?: Source;
  patch: (values: Partial<Draft>) => void;
}

export function IdentityEditor({ draft, jobs, src, source, patch, instructions = identitySamples }: IdentityEditorProps) {
  const { identity, views, width, height } = draft;
  // Keep hand-written outfit descriptions separate from pose and expression instructions.
  // These drafts are local to this anchor and never sent as part of a batch.
  type Selection = Pick<Draft, "prompt" | "promptSession" | "sourcePrompt" | "trendIds" | "views">;
  const choices = useRef<Partial<Record<Identity["mode"] | "general", Selection>>>({});
  const parent = jobs.find(j => j.id === draft.parentJobId);
  const poseOnly = parent?.identity?.mode === "pose";
  const wardrobe = parent?.identity?.mode === "outfit";
  const outfit = identity?.mode === "outfit";
  const expression = identity?.mode === "expression";
  const size = source && identitySize(source, !!draft.lowMemory);
  const mismatch = source && !compatible(source, width, height);
  const switchMode = (mode?: Identity["mode"]) => {
    if (mode === identity?.mode) return;
    const { prompt, promptSession, sourcePrompt, trendIds } = draft;
    choices.current[identity?.mode ?? "general"] = { prompt, promptSession, sourcePrompt, trendIds, views };
    const previous = choices.current[mode ?? "general"];
    // Persisted wardrobe jobs have already released the original outfit locks.
    // Match Studio::prepare when those jobs return to pose or regular editing.
    const locks = { ...draft.locks, ...parent?.locks,
      ...jobs.find(j => j.id === draft.revisionOf)?.locks };
    if (!mode) {
      patch({ identity: undefined, excluded: [], locks,
        ...(previous ?? { views: [""], prompt: "", promptSession: undefined, sourcePrompt: undefined, trendIds: [] }) });
      return;
    }
    if (!source?.face || !size) return;
    // A deliberate return to a known character reuses that character's last face
    // frame. Never transfer coordinates or region masks between different people.
    const prior = [...jobs].reverse().find(j => !isTrashed(j) && j.identity?.anchorId === source.id);
    const face = identity?.face ?? prior?.identity?.face ?? parent?.identityMatch ?? source.face;
    const fallback = mode === "outfit" ? "" : instructions[mode];
    const next = identity ? fallback : promptFor(draft, mode, fallback);
    const defaults = mode === "outfit" ? [""] : mode === "expression" ? [...expressionViews] : [poseViews[0]];
    const selected = views.filter(view => (mode === "expression" ? expressionViews : poseViews).includes(view));
    patch({
      identity: { mode, anchorId: source.id, face },
      ...(mismatch ? size : {}), excluded: [], locks,
      ...(previous ?? { views: mode !== "outfit" && selected.length ? selected : defaults,
        ...(next === prompt ? {} : { prompt: next, promptSession: undefined, sourcePrompt: undefined }) }),
      portraitCrop: undefined, mirrorRear: undefined, rearPatches: undefined, faceMask: undefined,
    });
  };

  return <section className="identity-editor">
    <div className="row">
      <strong>동일 인물 유지</strong>
      {identity && <small className="flex accent"><LockKeyhole />참조 ID {identity.anchorId.slice(0, 8)}</small>}
    </div>
    <div className="segmented" role="group" aria-label="캐릭터 편집 방식">
      <button aria-pressed={!identity} onClick={() => switchMode()}>일반 편집</button>
      <button aria-pressed={identity?.mode === "pose"} disabled={!source?.face || !size || poseOnly}
        onClick={() => switchMode("pose")}><PersonStanding />포즈 변경</button>
      <button aria-pressed={expression} disabled={!source?.face || !size}
        onClick={() => switchMode("expression")}><Smile />표정 변경</button>
      <button aria-pressed={outfit} disabled={!source?.face || !size || poseOnly}
        onClick={() => switchMode("outfit")}><Shirt />의상 변경</button>
    </div>
    {source && (!source.face || !size) && <p className="warn">가로·세로 각각 64px 이상, 가로세로 비율이 1:3~3:1인 기준본을 선택하세요.</p>}
    {poseOnly ? <p>채택한 포즈와 의상을 유지하며 표정을 바꿉니다. 다른 포즈나 의상을 만들려면 일반 편집에서 의상 기준본을 다시 선택하세요.</p> :
      wardrobe ? <p className="accent">채택한 의상을 기준으로 포즈와 표정을 바꿀 수 있습니다. 다른 기준본은 일반 편집에서 선택하세요.</p> :
      !identity ? <p>정면 전신에서 포즈·표정·의상 중 바꿀 항목을 선택하세요.</p> :
      <p>다른 기준본을 선택하려면 일반 편집으로 돌아가세요.</p>}
    {identity && <>
      {mismatch && size && <p className="warn">기준본과 가로세로 비율 차이가 3%를 넘습니다.{" "}
        <button className="text-link" onClick={() => patch(size)}>{size.width} × {size.height}px로 맞추기</button>
      </p>}
      {src && <PortraitFrame head expression={expression} src={src} crop={identity.face}
        change={face => { if (face) patch({ identity: { ...identity, face } }); }} />}
      {outfit ? <>
        <p>의상·장식·색상 고정을 풉니다. 머리 위치와 크기가 맞으면 기준본 얼굴을 보존합니다. 편집 프롬프트에 새 의상을 적어 주세요.</p>
        {src && <RearPatches outfit src={src} width={width} height={height} patches={identity.regions}
          change={regions => patch({ identity: { ...identity, regions } })} />}
      </> : <>
        <div className="choices" role="group" aria-label={expression ? "표정 선택" : "포즈 선택"}>
          {["", ...(expression ? expressionViews : poseViews)].map(view => {
            const active = views.includes(view);
            const sample = expression ? instructions.expression : instructions.pose;
            return <button key={view} className="chip" aria-pressed={active} onClick={() => {
              const next = !view ? [""] : active ? views.filter(v => v !== view) : [...views.filter(Boolean), view];
              patch({ views: next, excluded: [], ...(!draft.prompt.trim() || draft.prompt === sample
                ? { prompt: view ? sample : "" } : {}) });
            }}>{view ? variantName("character", view) : expression ? "표정 직접 입력" : "포즈 직접 입력"}</button>;
          })}
        </div>
        {expression ? <p>{views.includes("") ? "편집 프롬프트에 원하는 표정을 적어 주세요." : "선택한 표정마다 전신 한 장을 만듭니다."}</p> :
          <p>{views.includes("") ? "편집 프롬프트에 원하는 동작을 적어 주세요." : "걷기와 달리기를 함께 선택하면 시드마다 두 장을 만듭니다."} 얼굴은 정면을 향하고 의상과 체형은 유지하도록 지시합니다.</p>}
      </>}
    </>}
  </section>;
}
