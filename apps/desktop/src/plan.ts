import type { Batch, Diagnosis, Identity, Job, Kind, Project, Reference, Style, StyleImages } from "./api";
import type { PromptSession } from "./prompt/compose";

const sizes = [
  ["전신", 832, 1216, 624, 912],
  ["정방형", 1024, 1024, 768, 768],
  ["가로형", 1280, 720, 960, 544],
  ["소형", 512, 512, 512, 512],
] as const;
export const presetsFor = (low: boolean) => sizes.map(([name, w, h, lw, lh]) =>
  [low ? lw : w, low ? lh : h, name] as const);
export const editAvailable = (diagnosis?: Diagnosis | null, low = false) =>
  !!(low ? diagnosis?.lowMemoryEditReady : diagnosis?.editReady);

export const kinds = { character: "캐릭터", background: "배경" };
export const variants = {
  character: [
    ["기본", ""],
    ["정면", "Full-body front view, facing the viewer."],
    ["왼쪽 측면", "Full-body profile showing the character's own left side."],
    ["후면", "Full-body rear view, facing away from the viewer."],
    ["초상화", "Head and shoulders portrait, a neutral expression."],
    ["미소", "Head and shoulders portrait with a gentle smile."],
    ["놀람", "Head and shoulders portrait with a surprised expression."],
    ["찡그림", "Head and shoulders portrait with a serious frown."],
    ["걷기", "Full body, dynamic walking pose, mid-stride."],
    ["달리기", "Full body, running pose with natural balance."],
  ],
  background: [
    ["기본", ""],
    ["일출", "Early sunrise, warm light on the horizon."],
    ["낮", "Bright daylight, clear shadows."],
    ["노을", "Golden sunset, long shadows."],
    ["밤", "Moonlit night, deep blue shadows."],
    ["안개", "Low fog, atmospheric perspective."],
    ["비", "Rain with wet surfaces and soft reflections."],
  ],
};
export const rearView = variants.character[3][1];
export const poseViews = variants.character.slice(8).map(([, text]) => text);
export const clothingLocks = ["outfit", "ornaments", "colors"];
export function activeLocks(batch: Pick<Batch, "identity" | "locks">) {
  if (batch.identity?.mode !== "outfit") return batch.locks;
  return Object.fromEntries(Object.entries(batch.locks ?? {}).filter(([key]) => !clothingLocks.includes(key)));
}
export const identitySamples = {
  pose: "Keep the same outfit, accessories and illustration style.",
  expression: "Keep the same hairstyle and facial proportions.",
  outfit: "Dress the character in a cropped windbreaker with oversized sleeves and tapered cargo pants.",
};
export const styledIdentitySamples = { ...identitySamples, pose: "Keep the same outfit and accessories." };
export const identityModes = { pose: "포즈 변경", expression: "표정 변경", outfit: "의상 변경" };
export const identityViewName = (mode: Identity["mode"], view: string) =>
  mode === "outfit" ? identityModes.outfit : view ? variantName("character", view)
    : mode === "expression" ? "직접 지정한 표정" : "직접 지정한 포즈";
// Same fixed ellipse used for full-body expression compositing, relative to identity.face.
export const expressionMask = { cx: 500, cy: 600, rx: 250, ry: 300 };
export const expressionViews = variants.character.slice(5, 8).map(([, view]) => view);
export const isPortraitView = (value: string) => variants.character[4][1] === value || expressionViews.includes(value);
export const samples: Record<Kind, string> = {
  character: "A young adult lighthouse keeper with silver hair, a moss green coat and a brass lantern filled with glowing seeds on the left hip. Game character, plain ivory background, centered composition, generous space around the figure.",
  background: "A small coastal village beneath a green-roofed lighthouse. Windblown pines in the foreground, terracotta roofs in the middle distance, layered cliffs along the horizon. Side-scrolling game scenery, a clear walking path across the lower quarter.",
};
export const contentSamples: Record<Kind, string> = {
  character: "Keep the exact same character, face, hairstyle, outfit, colors and equipment attachment points.",
  background: "Keep the same camera angle, horizon, landmarks and paths.",
};
export const editSamples: Record<Kind, string> = {
  character: contentSamples.character + " Preserve the original illustration style.",
  background: contentSamples.background + " Change the lighting to moonlight with a few warm lights in the distance.",
};
// A style reference is selected by revision, never serialized into the user's prompt.
export type TextField = Exclude<keyof Style, keyof StyleImages>;
export function styleNote(style: StyleImages) {
  if (!style.styleReferenceId) return "";
  return (style.secondaryStyleReferenceId ? " · 화풍 이미지 2장" : " · 화풍 이미지")
    + (style.useStyleSwatches ? " · 일부만 참조" : "")
    + (style.paletteStrength ? ` · 팔레트 보정 ${style.paletteStrength}%` : "");
}
export function primaryLabel(style: StyleImages) {
  return style.secondaryStyleReferenceId ? "캐릭터 화풍 이미지" : "기준 화풍 이미지";
}
const styleLabels: Record<TextField, string> = {
  technique: "Art style",
  palette: "Color palette", line: "Line weight", lighting: "Lighting", detail: "Level of detail", exclusions: "Avoid",
};
export function stylePrompt(style: Style, legacy = false) {
  const fields = (Object.keys(styleLabels) as TextField[]).filter(k => style[k]?.trim())
    .map(k => `${styleLabels[k]}: ${style[k]?.trim()}`);
  return fields.reduce((out, field) => out ? out + (!legacy && out.endsWith(".") ? " " : ". ") + field : field, "");
}
export function variantName(kind: Kind, view: string) {
  return variants[kind].find(([, text]) => text === view)?.[0] ?? view;
}
export function jobName(job: Job) {
  if (job.identity) return `동일 인물 · ${identityViewName(job.identity.mode, job.view)}`;
  return `${kinds[job.kind]} · ${variantName(job.kind, job.view)}${job.referenceId ? " · 참조 편집" : ""}`;
}
export function randomSeed() {
  return crypto.getRandomValues(new Uint32Array(1))[0].toString();
}
export type Draft = Omit<Batch, "seeds"> & {
  seed: string; count: number; sourcePrompt?: string; promptSession?: PromptSession;
};
export function memoryDraft(draft: Draft, lowMemory: boolean): Draft {
  if (!!draft.lowMemory === lowMemory) return draft;
  // Preserve custom sizes and coordinates. Only switch matching preset pairs.
  const index = presetsFor(!!draft.lowMemory).findIndex(([w, h]) => w === draft.width && h === draft.height);
  const [width, height] = presetsFor(lowMemory)[index] ?? [draft.width, draft.height];
  return { ...draft, width, height, lowMemory, batchId: crypto.randomUUID() };
}
export function newDraft(project: Project, kind: Kind = "character", lowMemory = false): Draft {
  const [width, height] = presetsFor(lowMemory)[kind === "character" ? 0 : 2];
  return {
    batchId: crypto.randomUUID(), kind, width, height, lowMemory, version: project.version, projectStyle: true, mode: "simulation",
    prompt: "", views: [""], seed: randomSeed(), count: 1, excluded: [],
  };
}
export function reuseDraft(job: Job): Draft {
  const { width, height, kind, view, seed, version, prompt, mode } = job;
  // Stored prompts already include the selected view once.
  const suffix = view ? " " + view : "";
  const hasSuffix = suffix !== "" && prompt.endsWith(suffix);
  return {
    batchId: crypto.randomUUID(), kind, width, height, lowMemory: !!job.lowMemory, version, projectStyle: !!job.projectStyle,
    mode, seed, count: 1, excluded: [],
    referenceId: job.referenceId, identity: job.identity, trendIds: job.trendIds, locks: job.locks, scene: job.scene,
    parentJobId: job.parentJobId, revisionOf: job.revisionOf,
    portraitCrop: !job.identity && isPortraitView(view) ? job.portraitCrop ?? null : undefined,
    faceMask: !job.identity && isPortraitView(view) && job.portraitCrop ? job.faceMask : undefined,
    mirrorRear: view === rearView ? !!job.mirrorRear : undefined,
    rearPatches: view === rearView && job.mirrorRear ? job.rearPatches : undefined,
    views: [job.basePrompt || hasSuffix ? view : ""],
    prompt: job.basePrompt || (hasSuffix ? prompt.slice(0, -suffix.length) : prompt),
  };
}
// Use a face located in the actual saved PNG. A manually approved result can
// lack a match, in which case project the source box onto the output canvas.
function outputFace(job: Job, output: Reference, input?: Reference) {
  if (job.identityMatch) return job.identityMatch;
  const face = job.identity!.face;
  if (!input || input.id !== job.referenceId) return face;
  const sx = output.width / input.width, sy = output.height / input.height;
  const size = Math.min(output.width, output.height, Math.max(64, Math.round(face.size * Math.min(sx, sy))));
  const center = (p: number, ratio: number, max: number) =>
    Math.min(max - size, Math.max(0, Math.round((p + face.size * .5) * ratio - size * .5)));
  return { x: center(face.x, sx, output.width), y: center(face.y, sy, output.height), size };
}

export function deriveDraft(job: Job, reference?: Reference, jobs: Job[] = [], input?: Reference): Draft {
  const draft = reuseDraft(job);
  if (!reference) return { ...draft, revisionOf: job.id };
  const next = { ...draft, projectStyle: true, referenceId: reference.id,
    parentJobId: job.identity ? reference.parentJobId : job.id, revisionOf: undefined,
    portraitCrop: undefined, faceMask: undefined, mirrorRear: undefined, rearPatches: undefined,
    identity: undefined, prompt: "", views: [""], seed: randomSeed(), trendIds: [] };
  if (!job.identity) return next;
  const instructions = job.styleReferenceId ? styledIdentitySamples : identitySamples;
  if (reference.parentJobId === job.id) {
    // The studio promotes approved clothes, or a specific pose just for expressions.
    const expression = job.identity.mode === "pose";
    const mode = expression ? "expression" : "pose";
    return { ...next, locks: activeLocks(job), prompt: instructions[mode],
      identity: { mode, anchorId: reference.id, face: outputFace(job, reference, input) },
      views: expression ? [...expressionViews] : [poseViews[0]] };
  }
  // An expression on a pose returns to that pose's wardrobe for further poses.
  // The expression crop is in pose-pixel coordinates and cannot travel with it.
  const basis = job.identity.anchorId === reference.id ? job :
    jobs.find(j => j.id === job.parentJobId && j.identity?.anchorId === reference.id);
  if (!basis?.identity) return next;
  if (job.identity.mode === "outfit") return { ...next, identity: job.identity };
  return { ...next, locks: basis.locks, identity: { mode: "pose", anchorId: reference.id, face: basis.identity.face },
    prompt: instructions.pose, views: [basis.view && poseViews.includes(basis.view) ? basis.view : poseViews[0]] };
}
export function updateReference(draft: Draft, previous: Job | undefined, parent: Job | undefined, reference?: Reference) {
  const locks = Object.fromEntries(Object.entries(draft.locks ?? {}).filter(([key]) => !previous?.locks?.[key]));
  const scene = Object.fromEntries(Object.entries(draft.scene ?? {}).filter(([key]) => !parent?.locks?.[key]));
  return { ...draft, referenceId: reference?.id, parentJobId: reference?.parentJobId, revisionOf: undefined,
    identity: undefined,
    portraitCrop: undefined, faceMask: undefined, mirrorRear: undefined, rearPatches: undefined,
    scene: { ...parent?.scene, ...scene }, locks: { ...locks, ...parent?.locks } };
}
export function promptLength(prompt: string, views: string[]) {
  return [...prompt.trim()].length + Math.max(0, ...views.map(v => v ? [...v].length + 1 : 0));
}
export function buildBatch(draft: Draft): Batch | string {
  const { seed, count, sourcePrompt: _sourcePrompt, promptSession: _promptSession, ...batch } = draft;
  const characterReference = batch.kind === "character" && !!batch.referenceId;
  if (batch.identity) {
    const { anchorId, mode, regions } = batch.identity;
    if (!characterReference || anchorId !== batch.referenceId) return "동일 인물 유지에 사용할 기준본을 다시 선택하세요.";
    const allowed = mode === "expression" ? expressionViews : mode === "pose" ? poseViews : [];
    if (batch.views.some(view => view && !allowed.includes(view))) {
      return "포즈 변경은 걷기·달리기, 표정 변경은 미소·놀람·찡그림 또는 직접 입력, 의상 변경은 기본 자세를 선택하세요.";
    }
    batch.locks = activeLocks(batch);
    if (mode !== "outfit" || !regions?.length) {
      batch.identity = { mode, anchorId, face: batch.identity.face };
    }
  }
  if (batch.identity || !characterReference || !batch.views.some(isPortraitView) || !batch.portraitCrop) delete batch.portraitCrop;
  if (!batch.portraitCrop || batch.width !== batch.height) delete batch.faceMask;
  if (characterReference && batch.views.includes(rearView)) batch.mirrorRear ??= true;
  else delete batch.mirrorRear;
  if (!batch.mirrorRear || !batch.rearPatches?.length) delete batch.rearPatches;
  if (!batch.prompt.trim() && batch.identity) return batch.identity.mode === "outfit"
    ? "새 의상을 적거나 자동 편집기에서 의상을 선택하세요." : batch.identity.mode === "expression"
      ? "표정을 설명하거나 예시를 입력하세요." : "포즈를 설명하거나 예시를 입력하세요.";
  if (!batch.prompt.trim()) return batch.referenceId
    ? "참조 이미지에서 유지할 요소와 바꿀 내용을 적어 주세요."
    : "프롬프트를 입력하면 조합을 확인할 수 있습니다.";
  if (!batch.views.length) return "변형을 한 개 이상 선택하세요.";
  if (promptLength(batch.prompt, batch.views) > 4000) {
    return "변형 문구를 포함해 4,000자 이하로 작성하세요.";
  }
  if (![batch.width, batch.height].every(n => n >= 512 && n <= 1536 && n % 16 === 0) ||
      batch.width * batch.height > 1572864) return "크기는 각 변 512~1536px, 16의 배수, 총 1,572,864픽셀 이하입니다.";
  if (!Number.isInteger(count) || count < 1 || count * batch.views.length > 100) {
    return "시드 수는 1 이상, 전체 조합은 100개까지 가능합니다.";
  }
  if (!/^(0|[1-9]\d{0,19})$/.test(seed) || BigInt(seed) + BigInt(count - 1) > 18446744073709551615n) {
    return "시드 범위는 0~18446744073709551615입니다. 앞에 불필요한 0을 넣지 마세요.";
  }
  const clean = (fields: Record<string, string> = {}) => Object.fromEntries(
    Object.entries(fields).filter(([, value]) => value.trim()).map(([key, value]) => [key, value.trim()]),
  );
  return { ...batch, scene: clean(batch.scene), locks: clean(batch.locks),
    seeds: Array.from({ length: count }, (_, i) => String(BigInt(seed) + BigInt(i))) };
}
export const awaitingCheck = (job: Job) => successful(job) && job.quality === "검사 대기";
export const pending = (job: Job) => awaitingCheck(job) || ["queued", "submitting", "submitted", "running", "saving"].includes(job.state);
export const isTrashed = (job: Job) => job.trashedAt != null;
export const successful = (job: Job) => !isTrashed(job) && job.state === "succeeded" && job.mode === "real" && !!job.output;
export function timestamp(value: number) {
  return new Date(value).toLocaleString("ko-KR", {
    year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false,
  });
}
