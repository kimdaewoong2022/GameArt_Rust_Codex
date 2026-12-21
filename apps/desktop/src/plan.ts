import type { Batch, Job, Kind, Project, Reference, Style } from "./api";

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
export const expressionViews = variants.character.slice(5, 8).map(([, view]) => view);
export const isPortraitView = (value: string) => variants.character[4][1] === value || expressionViews.includes(value);
export const samples: Record<Kind, string> = {
  character: "A young adult lighthouse keeper with silver hair, a moss green coat and a brass lantern filled with glowing seeds on the left hip. Stylized hand-painted game character, plain ivory background, centered composition, generous space around the figure.",
  background: "A small coastal village beneath a green-roofed lighthouse. Windblown pines in the foreground, terracotta roofs in the middle distance, layered cliffs along the horizon. Hand-painted side-scrolling game scenery, a clear walking path across the lower quarter.",
};
export const editSamples: Record<Kind, string> = {
  character: "Keep the exact same character, face, hairstyle, outfit, colors and equipment attachment points. Preserve the original illustration style.",
  background: "Keep the same camera angle, horizon, landmarks and paths. Change the lighting to moonlight with a few warm lights in the distance.",
};
const styleLabels: Record<keyof Style, string> = {
  palette: "Color palette", line: "Line weight", lighting: "Lighting", detail: "Level of detail", exclusions: "Avoid",
};
export function stylePrompt(style: Style) {
  return (Object.keys(styleLabels) as (keyof Style)[]).filter(k => style[k].trim())
    .map(k => `${styleLabels[k]}: ${style[k].trim()}`).join(". ");
}
export function variantName(kind: Kind, view: string) {
  return variants[kind].find(([, text]) => text === view)?.[0] ?? view;
}
export function jobName(job: Job) {
  return `${kinds[job.kind]} · ${variantName(job.kind, job.view)}${job.referenceId ? " · 참조 편집" : ""}`;
}
export function randomSeed() {
  return crypto.getRandomValues(new Uint32Array(1))[0].toString();
}
export type Draft = Omit<Batch, "seeds"> & { seed: string; count: number; sourcePrompt?: string };
export function newDraft(project: Project, kind: Kind = "character"): Draft {
  const [width, height] = kind === "character" ? [832, 1216] : [1280, 720];
  return {
    batchId: crypto.randomUUID(), kind, width, height, version: project.version, mode: "simulation",
    prompt: "", views: [""], seed: randomSeed(), count: 1, excluded: [],
  };
}
export function reuseDraft(job: Job): Draft {
  const { width, height, kind, view, seed, version, prompt, mode } = job;
  // Stored prompts already include the selected view once.
  const suffix = view ? " " + view : "";
  const hasSuffix = suffix !== "" && prompt.endsWith(suffix);
  return {
    batchId: crypto.randomUUID(), kind, width, height, version, mode, seed, count: 1, excluded: [],
    referenceId: job.referenceId, trendIds: job.trendIds, locks: job.locks, scene: job.scene,
    parentJobId: job.parentJobId, revisionOf: job.revisionOf,
    portraitCrop: isPortraitView(view) ? job.portraitCrop ?? null : undefined,
    faceMask: isPortraitView(view) && job.portraitCrop ? job.faceMask : undefined,
    mirrorRear: view === rearView ? !!job.mirrorRear : undefined,
    rearPatches: view === rearView && job.mirrorRear ? job.rearPatches : undefined,
    views: [job.basePrompt || hasSuffix ? view : ""],
    prompt: job.basePrompt || (hasSuffix ? prompt.slice(0, -suffix.length) : prompt),
  };
}
export function deriveDraft(job: Job, reference?: Reference): Draft {
  const draft = reuseDraft(job);
  if (!reference) return { ...draft, revisionOf: job.id };
  return { ...draft, referenceId: reference.id, parentJobId: job.id, revisionOf: undefined,
    portraitCrop: undefined, faceMask: undefined, mirrorRear: undefined, rearPatches: undefined,
    prompt: "", views: [""], seed: randomSeed(), trendIds: [] };
}
export function updateReference(draft: Draft, previous: Job | undefined, parent: Job | undefined, reference?: Reference) {
  const locks = Object.fromEntries(Object.entries(draft.locks ?? {}).filter(([key]) => !previous?.locks?.[key]));
  const scene = Object.fromEntries(Object.entries(draft.scene ?? {}).filter(([key]) => !parent?.locks?.[key]));
  return { ...draft, referenceId: reference?.id, parentJobId: reference?.parentJobId, revisionOf: undefined,
    portraitCrop: undefined, faceMask: undefined, mirrorRear: undefined, rearPatches: undefined,
    scene: { ...parent?.scene, ...scene }, locks: { ...locks, ...parent?.locks } };
}
export function buildBatch(draft: Draft): Batch | string {
  const { seed, count, sourcePrompt: _sourcePrompt, ...batch } = draft;
  const characterReference = batch.kind === "character" && !!batch.referenceId;
  if (!characterReference || !batch.views.some(isPortraitView) || !batch.portraitCrop) delete batch.portraitCrop;
  if (!batch.portraitCrop || batch.width !== batch.height) delete batch.faceMask;
  if (characterReference && batch.views.includes(rearView)) batch.mirrorRear ??= true;
  else delete batch.mirrorRear;
  if (!batch.mirrorRear || !batch.rearPatches?.length) delete batch.rearPatches;
  if (!batch.prompt.trim()) return batch.referenceId
    ? "참조 이미지에서 유지할 요소와 바꿀 내용을 적어 주세요."
    : "프롬프트를 입력하면 조합을 확인할 수 있습니다.";
  if (!batch.views.length) return "변형을 한 개 이상 선택하세요.";
  if (batch.views.some(v => [...batch.prompt.trim()].length + (v ? [...v].length + 1 : 0) > 4000)) {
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
