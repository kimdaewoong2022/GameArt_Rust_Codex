import { expect, it } from "vitest";
import { buildBatch, expressionViews, promptLength, type Draft } from "../plan";
import { choices } from "./catalog";
import { abilities, editorContext, initialRecipe, needsPromptReview, palettes, propose, remix, stats } from "./compose";

const draft: Draft = {
  kind: "character", version: 1, prompt: "", views: [""], seed: "12", count: 1, width: 832, height: 1216,
  batchId: "new", mode: "simulation", excluded: [],
};

it("pairs every genre with complete, distinct character and background concepts", () => {
  const count = choices.genre.length;
  for (const options of [...Object.values(choices), palettes]) expect(options).toHaveLength(count);
  const prompts = new Set<string>();
  for (const kind of ["character", "background"] as const) {
    choices.genre.forEach(([genre, text], index) => {
      const recipe = initialRecipe(genre, kind);
      const { patch } = propose({ ...draft, kind }, recipe, false);
      const subject = kind === "character" ? choices.role : choices.place;
      const feature = kind === "character" ? choices.signature : choices.landmark;
      expect(patch.prompt.startsWith(subject[index][1] + " in " + text + ".")).toBe(true);
      expect(patch.prompt).toContain(feature[index][1]);
      expect(patch.prompt).toContain(choices.style[index][1]);
      expect(patch.prompt).not.toMatch(/undefined|[가-힣]|\s\s/);
      prompts.add(patch.prompt);
    });
  }
  expect(prompts.size).toBe(count * 2);
});

it("maps each nonzero stat to a visual change and preserves it across remixes", () => {
  const recipe = initialRecipe("RPG", draft.kind);
  const initial = propose(draft, recipe, false).patch.prompt;
  const variations = new Set<string>();
  for (const key of stats) {
    for (const level of [1, 2, 3]) {
      const levels = { ...recipe.levels, [key]: level };
      const variant = { ...recipe, levels };
      const prompt = propose(draft, variant, false).patch.prompt;
      expect(prompt).toContain(abilities[key][level][1]);
      expect(prompt).not.toEqual(initial);
      expect(remix(variant, editorContext(draft)).levels).toEqual(levels);
      variations.add(prompt);
    }
  }
  expect(variations.size).toBe(12);
});

it("keeps pins, notes, and omitted fields when mixing genres", () => {
  const recipe = initialRecipe("다크 판타지 RPG", draft.kind);
  recipe.picks.outfit = -1;
  recipe.pins = ["outfit", "palette", "signature"];
  recipe.note = "A tassel of braided rain.";
  const updated = remix(recipe, editorContext(draft), 1);
  expect(updated.picks).toMatchObject({ genre: 1, style: 1, outfit: -1, palette: 5, signature: 5 });
  const { patch } = propose(draft, updated, false);
  expect(patch.prompt).not.toContain(choices.outfit[1][1]);
  expect(patch.prompt.endsWith(recipe.note)).toBe(true);
  expect(propose({ ...draft, ...patch }, updated, false).patch.prompt).toBe(patch.prompt);
});

it("flags changed locks without rewriting accepted text or copying locked details into the base prompt", () => {
  const recipe = initialRecipe("", draft.kind);
  recipe.levels.guard = 3;
  const accepted = { ...draft, ...propose(draft, recipe, false).patch };
  expect(needsPromptReview(accepted)).toBe(false);
  const locked = { ...accepted, locks: { hair: "shaved head", colors: "indigo", equipment: "woven basket" } };
  expect(needsPromptReview(locked)).toBe(true);
  expect(locked.prompt).toContain(choices.gear[0][1]);
  const { patch } = propose(locked, recipe, false);
  for (const fragment of [choices.appearance[0][1], choices.gear[0][1], "pine green", "crystal facets", "woven basket"]) {
    expect(patch.prompt).not.toContain(fragment);
  }
  expect(buildBatch({ ...locked, ...patch })).toMatchObject({ locks: locked.locks });
  const handEdited = { ...locked, prompt: locked.prompt.replace("gardener", "sailor") };
  expect(propose(handEdited, recipe, false).patch.prompt.startsWith(handEdited.prompt)).toBe(true);
  expect(needsPromptReview(handEdited)).toBe(false);
});

it("keeps reference portraits free of equipment changes, including mixed view batches", () => {
  const recipe = initialRecipe("SF", draft.kind);
  recipe.target = "gear";
  const reference = { ...draft, referenceId: "ref" };
  const { patch } = propose(reference, recipe, false);
  expect(patch.prompt).toContain("Change only the equipment");
  const portrait = { ...reference, ...patch, views: ["", ...expressionViews] };
  expect(needsPromptReview(portrait)).toBe(true);
  const adjusted = propose(portrait, recipe, false);
  expect(adjusted.context.targets).toEqual(["keep"]);
  expect(adjusted.patch.prompt).toContain("facial features");
  expect(adjusted.patch.prompt).not.toContain("equipment");
  expect(adjusted.patch.prompt).not.toContain(expressionViews[0]);
});

it("counts Unicode scalars and the longest view at the same boundary as the batch", () => {
  const views = ["", "1234", "1"];
  const prompt = "🌿".repeat(3995);
  expect(promptLength(prompt, views)).toBe(4000);
  expect(buildBatch({ ...draft, prompt, views })).toMatchObject({ views });
  expect(buildBatch({ ...draft, prompt: prompt + "빛", views })).toMatch(/4,000/);
});
