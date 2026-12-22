import type { IdeaRequest, Kind, Project, PromptIdea, Style } from "../api";
import { contentSamples, editSamples, identitySamples, isPortraitView, styledIdentitySamples, stylePrompt, type Draft } from "../plan";
import { choices, type Field } from "./catalog";

export const palettes = [
  ["숲과 별빛", "#21443E", "#83BC96", "#FFD37C", "pine green", "sage", "gold"],
  ["극지의 신호", "#253651", "#9DDAE8", "#FF764B", "slate blue", "ice blue", "signal orange"],
  ["먹과 연지", "#333541", "#EADDC4", "#D75651", "ink black", "rice paper ivory", "vermilion"],
  ["살구 우유", "#835562", "#FFBE94", "#FFF0C4", "mulberry", "apricot", "buttercream"],
  ["녹슨 황동", "#3D3843", "#AE714C", "#F0C879", "charcoal", "burnt sienna", "brass"],
  ["황혼의 자수정", "#302443", "#997FCA", "#B5EDD5", "deep violet", "amethyst", "pale mint"],
  ["석호의 산호", "#175060", "#4AC7BE", "#FF907E", "deep teal", "turquoise", "coral"],
  ["네온 소다", "#372F72", "#FD70A1", "#ACF6FF", "indigo", "hot pink", "electric cyan"],
] as const;

// Each level describes something visible in a still image. Zero omits the cue.
export const abilities = {
  power: ["힘", ["다부진 손", "Their hands show the calluses of heavy work."],
    ["힘줄이 선 팔", "Taut tendons stand out along their forearms."],
    ["강인한 근육", "Heavy bands of muscle stand out across their arms and shoulders."]],
  speed: ["민첩", ["가벼운 자세", "They balance lightly on the balls of their feet."],
    ["바람의 흔적", "Fine streaks of displaced air trace their limbs."],
    ["번개 잔상", "Tapered afterimages trail their limbs in a sharp zigzag."]],
  magic: ["마력", ["빛나는 손끝", "A faint glow clings to their fingertips."],
    ["맴도는 불씨", "Small sparks circle each wrist in a tight spiral."],
    ["떠오른 마법진", "A bright ring of interlocking glyphs hovers behind their shoulders."]],
  guard: ["방어", ["가죽 덧댐", "Soft leather padding covers their elbows."],
    ["겹판 보호대", "Overlapping plates protect their forearms."],
    ["결정 방벽", "A translucent shield of interlocking crystal facets surrounds them."]],
} as const;
export type Stat = keyof typeof abilities;
export const stats = Object.keys(abilities) as Stat[];
// -1 omits a field. The model option is kept separately from preset indices,
// so a generated value can be reselected after trying a catalog option.
export const MODEL_PICK = -2;
export const names: Record<Field, string> = {
  genre: "게임 장르", style: "아트 스타일", role: "역할", personality: "성격", appearance: "외형",
  outfit: "의상", gear: "장비", signature: "고유 특징", place: "장소", layers: "전경과 원경",
  layout: "시점과 플레이 영역", landmark: "랜드마크", lighting: "조명", palette: "색상 팔레트",
};
export type EditTarget = "keep" | "lighting" | "style" | "palette" | "gear" | "outfit" | "landmark";
export interface Recipe {
  picks: Record<Field, number>;
  pins: Field[];
  levels: Record<Stat, number>;
  note: string;
  target: EditTarget;
  idea?: PromptIdea & Pick<IdeaRequest, "modelId" | "count" | "genre" | "brief" | "avoid">;
}
export interface PromptSession {
  recipe: Recipe;
  block: string;
}

const genres = [/\bsf\b|sci[- ]?fi|우주|공상과학/i, /동양|설화|무협|folk/i,
  /힐링|경영|농장|cozy|simulat/i, /스팀펑크|전략|steam|strateg/i, /다크|로그라이|dark|rogue/i,
  /해양|항해|바다|ocean|\bsea/i, /도시|액션|urban|action/i];

export function initialRecipe(genre: string, kind: Kind): Recipe {
  // Generic RPG and fantasy names are less specific than e.g. "다크 판타지 RPG".
  const index = genres.findIndex(pattern => pattern.test(genre)) + 1;
  const picks = Object.fromEntries(Object.keys(names).map(key => [key, index])) as Recipe["picks"];
  return { picks, pins: [], levels: { power: 0, speed: 0, magic: 0, guard: 0 }, note: "",
    target: kind === "character" ? "keep" : "lighting" };
}

export function techniqueName(value?: string) {
  return choices.style.find(([, text]) => text === value)?.[0] ?? value?.trim();
}

export function editorContext(draft: Draft, style?: Style) {
  const character = draft.kind === "character";
  const reference = !!draft.referenceId;
  const portrait = character && draft.views.some(isPortraitView);
  const expression = draft.identity?.mode === "expression";
  const fields: (keyof typeof choices)[] = character
    ? ["role", "personality", "appearance", "outfit", "gear", "lighting"]
    : ["place", "layout", "layers", "lighting"];
  const feature: keyof typeof choices = character ? "signature" : "landmark";
  const specified = (...keys: string[]) => keys.some(key => draft.locks?.[key]?.trim() || draft.scene?.[key]?.trim());
  // The image supplies these directions when a written value is absent. Leave
  // the subject and composition editable, including for style-only requests.
  const image = style?.secondaryStyleReferenceId ? "캐릭터·배경 화풍 이미지" : style?.styleReferenceId ? "기준 화풍 이미지" : undefined;
  const projectFields: Partial<Record<Field, string>> = draft.projectStyle && style ? {
    style: techniqueName(style.technique) || image, lighting: style.lighting.trim() || image,
    palette: style.palette.trim() || image,
  } : {};
  const reserved: Partial<Record<Field, boolean>> = {
    style: !!projectFields.style, lighting: !!projectFields.lighting,
    appearance: specified("body", "proportions", "face", "hair", "headwear"),
    outfit: draft.identity?.mode !== "outfit" && specified("outfit", "ornaments"),
    gear: specified("weapon", "weaponSide", "equipment", "orientation"),
    palette: !!projectFields.palette || specified("colors"), place: specified("place"), layers: specified("foreground", "middle", "distance"),
    layout: specified("camera", "perspective", "playArea"),
  };
  const edits: EditTarget[] = draft.identity ? [draft.identity.mode === "outfit" ? "outfit" : "keep"] : character
    ? portrait ? ["keep"] : ["keep", "lighting", "style", "palette", "outfit", "gear"]
    : ["keep", "lighting", "style", "palette", "landmark"];
  const targets = edits.filter(k => k === "keep" || !reserved[k]);
  const options: Field[] = ["style", ...fields, feature, "palette"];
  const available = options.filter(key => !reserved[key]);
  const activeStats = stats.filter(key => !(key === "guard" && (reserved.outfit || reserved.gear)) &&
    !(key === "power" && reserved.appearance));
  return { character, reference, portrait, expression, fields, feature, projectFields, reserved, available, targets, activeStats };
}
export type Context = ReturnType<typeof editorContext>;

export function nextPick(field: Field, current: number) {
  const count = field === "palette" ? palettes.length : choices[field].length;
  if (current < 0) return Math.floor(Math.random() * count);
  return (current + 1 + Math.floor(Math.random() * (count - 1))) % count;
}

// A genre change restores a coordinated set. Shuffle keeps the genre and mixes
// individual visual details. Neither operation touches notes, stats or pins.
export function remix(recipe: Recipe, context: Context, genre?: number): Recipe {
  const picks = { ...recipe.picks };
  if (genre !== undefined) picks.genre = genre;
  for (const key of context.available) {
    if (recipe.pins.includes(key)) continue;
    if (genre === MODEL_PICK && !recipe.idea?.fields[key]) continue;
    picks[key] = genre ?? nextPick(key, picks[key]);
  }
  return { ...recipe, picks };
}

function paletteText(index: number) {
  if (index < 0) return "";
  const [, , , , dark, mid, accent] = palettes[index];
  return `Use ${dark} and ${mid} with small accents of ${accent}.`;
}

function selectedText(recipe: Recipe, key: Field) {
  const index = recipe.picks[key];
  if (index === MODEL_PICK) return recipe.idea?.fields[key]?.text ?? "";
  if (index < 0) return "";
  return key === "palette" ? paletteText(index) : choices[key][index][1];
}

// Send only design constraints. Never include reference files, project paths,
// trend material or the free-form contents of the workshop prompt.
export function ideaConstraints(draft: Draft, recipe: Recipe, context: Context) {
  const fixed: Record<string, string> = {};
  for (const key of recipe.pins) {
    if (context.available.includes(key)) fixed[key] = selectedText(recipe, key);
  }
  for (const [key, locked] of Object.entries(context.reserved)) {
    if (locked) fixed[key] = "";
  }
  for (const [prefix, entries] of [["locks", draft.locks], ["scene", draft.scene]] as const) {
    for (const [key, value] of Object.entries(entries ?? {})) {
      if (value.trim()) fixed[prefix + "." + key] = value.trim();
    }
  }
  if (context.character) for (const key of context.activeStats) {
    const level = recipe.levels[key];
    if (level) fixed["stat." + key] = abilities[key][level][1];
  }
  return fixed;
}

export function selectIdea(recipe: Recipe, context: Context, idea: PromptIdea, request: IdeaRequest, avoid: string[]): Recipe {
  const picks = { ...recipe.picks };
  const fields = { ...recipe.idea?.fields };
  const keys: Field[] = ["genre", ...context.available];
  for (const key of keys) {
    const value = idea.fields[key];
    if (!value || recipe.pins.includes(key)) continue;
    fields[key] = value;
    picks[key] = MODEL_PICK;
  }
  const { modelId, count, genre, brief } = request;
  return { ...recipe, picks, idea: { title: idea.title, fields, modelId, count, genre, brief, avoid } };
}

export function compose(recipe: Recipe, context: Context) {
  const { levels, note } = recipe;
  const { reference, portrait, character, reserved, targets } = context;
  const text = (key: Field) => reserved[key] ? "" : selectedText(recipe, key);
  const sentences: string[] = [];
  if (reference) {
    const target = targets.includes(recipe.target) ? recipe.target : targets[0] ?? "keep";
    if (context.expression) {
      sentences.push(identitySamples.expression);
    } else if (character && portrait) {
      sentences.push(reserved.style ? "Preserve the same facial features, hairline and clothing as the reference."
        : "Preserve the same facial features, hairline, clothing and illustration style as the reference.");
    } else if (target === "keep") {
      const preserve = character ? "Keep the same character, proportions, hairstyle, outfit and equipment as the reference."
        : "Preserve the reference camera angle, terrain, paths and landmarks.";
      sentences.push(reserved.style ? preserve : preserve + " Preserve the original illustration style.");
    } else {
      const change = { lighting: "lighting", style: "rendering style", palette: "color palette",
        gear: "equipment", outfit: "clothing", landmark: "main landmark" }[target];
      sentences.push(`Change only the ${change} in the reference image.`, text(target),
        character ? "Preserve the character's identity, proportions and all other design details."
          : "Keep the same perspective, paths and placement of all other objects.");
    }
  } else {
    const subject = character ? text("role") || "A playable character" : text("place") || "A playable environment";
    sentences.push(`${subject} in ${text("genre")}.`);
    if (character) {
      sentences.push(text("personality"), text("appearance"), text("outfit"), text("gear"), text("signature"));
      for (const stat of context.activeStats) {
        const level = levels[stat];
        if (level) sentences.push(abilities[stat][level][1]);
      }
      sentences.push("Center the silhouette against a simple, contrasting backdrop.");
    } else {
      sentences.push(text("layout"), text("layers"), text("landmark"));
    }
    sentences.push(text("style"), text("palette"), text("lighting"));
  }
  return { description: sentences.filter(Boolean), note: note.trim() };
}

// Only update a block we can still identify exactly. Preserve surrounding manual
// edits and trend lines. Editing the block itself makes the whole text manual.
function promptParts(draft: Draft) {
  const { prompt, promptSession } = draft;
  if (!promptSession && draft.identity?.mode === "expression" && prompt === identitySamples.expression) {
    return { before: "", after: "", updating: false };
  }
  const block = promptSession?.block;
  if (block) {
    const pos = prompt.indexOf(block);
    const end = pos + block.length;
    if (pos >= 0 && prompt.lastIndexOf(block) === pos && (!pos || prompt[pos - 1] === "\n") &&
        (end === prompt.length || prompt[end] === "\n")) {
      return { before: prompt.slice(0, pos), after: prompt.slice(end), updating: true };
    }
  }
  return { before: prompt.trim() ? prompt + (prompt.endsWith("\n") ? "" : "\n") : "", after: "", updating: false };
}

export function propose(draft: Draft, recipe: Recipe, replace: boolean, style?: Style) {
  const context = editorContext(draft, style);
  const { description, note } = compose(recipe, context);
  const block = [description.join(" "), note].filter(Boolean).join("\n");
  const { before, after, updating } = promptParts(draft);
  const prompt = replace ? block : before + block + after;
  const patch = { prompt, promptSession: { recipe, block },
    trendIds: replace ? [] : draft.trendIds,
    sourcePrompt: prompt === draft.prompt && !replace ? draft.sourcePrompt : undefined };
  return { context, description, note, before, after, updating, patch };
}

// A later reference, expression or lock change can invalidate an accepted
// suggestion. Ask for a review instead of silently rewriting the user's draft.
export function needsPromptReview(draft: Draft, style?: Style) {
  if (!draft.promptSession) return false;
  const { updating, patch } = propose(draft, draft.promptSession.recipe, false, style);
  return updating && patch.prompt !== draft.prompt;
}

// Upgrade only complete lines inserted by the old "스타일 문구 추가" action.
// Exact matching keeps the artist's edits, including partial lines, intact.
export function applyProjectVersion(draft: Draft, from: Style, to: Project): Draft {
  const blocks = new Set([stylePrompt(from), stylePrompt(from, true)].filter(Boolean));
  const clean = (text: string) => {
    const body = text.split("\n").filter(line => !blocks.has(line.trim())).join("\n");
    if (draft.referenceId && to.style.styleReferenceId) {
      if (body === editSamples[draft.kind]) return contentSamples[draft.kind];
      if (draft.identity?.mode === "pose" && body === identitySamples.pose) return styledIdentitySamples.pose;
    }
    return body;
  };
  const next = { ...draft, batchId: crypto.randomUUID(), projectStyle: true, version: to.version,
    prompt: clean(draft.prompt), sourcePrompt: draft.sourcePrompt === undefined ? undefined : clean(draft.sourcePrompt) };
  if (!draft.promptSession) return next;
  const { recipe } = draft.promptSession;
  const prior = propose(next, recipe, false, draft.projectStyle ? from : undefined);
  if (!prior.updating || prior.patch.prompt !== next.prompt) return next;
  const updated = propose(next, recipe, false, to.style).patch;
  const source = next.sourcePrompt !== undefined && propose({ ...next, prompt: next.sourcePrompt }, recipe, false, to.style);
  return { ...next, ...updated, sourcePrompt: source && source.updating ? source.patch.prompt : next.sourcePrompt };
}

// A free-form description can mention material, lighting or colors for one
// object, so report recognizable competing directions without rewriting it.
const techniques = [
  /\bgouache\b|과슈/i, /\bcel[- ]shad(?:ed|ing)\b|셀 셰이딩/i, /\b(?:tapered ink strokes|ink wash)\b|수묵/i,
  /\bclay miniature\b|점토 미니어처/i, /\blow[- ]poly\b|로우 폴리/i, /\bwoodcut\b|목판화/i,
  /\bwatercolou?r\b|수채화/i, /\bpixel art\b|픽셀 아트/i, /\bphotorealis(?:m|tic)\b|실사풍/i,
];
export function styleWarning(prompt: string, style?: Style) {
  if (!style || !prompt) return "";
  const conflicts = [];
  const technique = style.technique?.trim();
  const directions = prompt.replace(/\b(?:avoid|no|not|never|without|exclude|excluding)\b[^.!?;\n]*/gi, "");
  if (technique && techniques.some(re => re.test(directions) && !re.test(technique))) conflicts.push("화풍");
  if (style.palette.trim() && palettes.some((_, i) => prompt.includes(paletteText(i)) &&
    !style.palette.includes(paletteText(i)))) conflicts.push("팔레트");
  if (style.lighting.trim() && choices.lighting.some(([, text]) => prompt.includes(text) &&
    !style.lighting.includes(text))) conflicts.push("조명");
  return conflicts.length ? `프로젝트 ${conflicts.join("·")} 설정과 다른 표현이 있습니다. 최종 문구를 확인하세요.` : "";
}
