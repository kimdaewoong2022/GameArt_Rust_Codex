import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import App from "./App";
import { api, type Job, type Project, type Snapshot } from "./api";
import { ProjectForm } from "./ProjectForm";
import { buildBatch, deriveDraft, newDraft, reuseDraft, stylePrompt } from "./plan";
import { choices } from "./prompt/catalog";
import { applyProjectVersion, editorContext, initialRecipe, propose, remix, styleWarning } from "./prompt/compose";
import { PromptEditor } from "./prompt/PromptEditor";

const project: Project = {
  id: "p", name: "마을", genre: "RPG", aspect: "16:9", version: 2,
  style: { technique: choices.style[0][1], palette: "navy and amber", lighting: "diffuse light",
    line: "thin", detail: "medium", exclusions: "logos" },
};
const previous = { ...project, version: 1, style: { ...project.style, technique: undefined, palette: "green." } };
const legacy = "A keeper.\n" + stylePrompt(previous.style, true);
const job: Job = {
  id: "j", batchId: "batch", version: 1, mode: "simulation", state: "simulated",
  kind: "character", view: "", seed: "5", width: 832, height: 1216,
  prompt: legacy, basePrompt: legacy, attempt: 1, error: null, createdAt: 1, sequence: 1, output: null,
};
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const change = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it("saves a project-wide preset, custom technique or no technique", () => {
  const save = vi.fn();
  render(<ProjectForm project={project} busy={false} onSave={save} />);
  screen.getByDisplayValue("과슈 일러스트");
  for (const value of [choices.style[2][1], "custom", ""]) {
    change("공통 화풍", value);
    if (value === "custom") change("화풍 설명", "Colored pencil.");
    click("스타일 v3 저장");
    const style = save.mock.calls.at(-1)![0].style;
    expect(style).toEqual({ ...project.style, technique: value === "custom" ? "Colored pencil." : value });
  }
});

it.each(["character", "background"] as const)("reserves project directions across %s shuffles and reference changes", kind => {
  const draft = newDraft(project, kind);
  const context = editorContext(draft, project.style);
  expect(context.reserved).toMatchObject({ style: true, palette: true, lighting: true });
  let recipe = initialRecipe("SF", kind);
  recipe.pins = ["style", "palette", "lighting"];
  for (const genre of [0, 2, undefined]) {
    recipe = remix(recipe, context, genre);
    const { patch } = propose(draft, recipe, false, project.style);
    expect(patch.prompt).not.toMatch(/cel shading|ice blue|Hard light from/i);
    expect(buildBatch({ ...draft, ...patch })).toMatchObject({ projectStyle: true, version: 2, prompt: patch.prompt });
  }
  const ref = { ...draft, referenceId: "ref" };
  expect(editorContext(ref, project.style).targets).toEqual(kind === "character" ? ["keep", "outfit", "gear"] : ["keep", "landmark"]);
  expect(propose(ref, { ...recipe, target: "style" }, false, project.style).patch.prompt).not.toMatch(/Change only|illustration style/);
  expect(editorContext(draft, { ...project.style, lighting: "" }).available).toContain("lighting");
});

it("removes stale auto suggestions on a style change without rewriting free text or notes", () => {
  const v1 = { ...previous, style: { ...previous.style, palette: "", lighting: "" } };
  const draft = { ...newDraft(v1), prompt: "A handwritten detail." };
  const recipe = { ...initialRecipe("SF", "character"), note: "Keep the bell." };
  const applied = { ...draft, ...propose(draft, recipe, false, v1.style).patch };
  expect(applied.prompt).toMatch(/cel shading/);
  const next = applyProjectVersion({ ...applied, sourcePrompt: applied.prompt }, v1.style, project);
  expect(next.prompt).not.toMatch(/cel shading|ice blue|Hard light/);
  expect(next.prompt).toMatch(/^A handwritten detail\./);
  expect(next.prompt).toMatch(/Keep the bell\.$/);
  expect(next.sourcePrompt).toBe(next.prompt);
  const manual = { ...applied, prompt: applied.prompt.replace("cel shading", "pixel art") };
  expect(applyProjectVersion(manual, v1.style, project).prompt).toBe(manual.prompt);
  expect(styleWarning(manual.prompt, project.style)).toMatch(/화풍/);
  expect(styleWarning("A clock tower. Avoid: pixel art.", project.style)).toBe("");
  expect(stylePrompt(project.style)).toContain("textured paper. Color palette:");
});

it("leaves the project fields to the engine when generating local model ideas", async () => {
  vi.spyOn(api, "models").mockResolvedValue(["local"]);
  vi.spyOn(api, "ideas").mockResolvedValue([{ title: "시계 수리공", fields: {
    genre: { label: "기계 문명", text: "a clockwork fantasy" },
    role: { label: "수리공", text: "A clock maker" },
    style: { label: "점토", text: "A clay miniature." },
  } }]);
  const apply = vi.fn();
  render(<PromptEditor draft={newDraft(project)} genre={project.genre} style={project.style}
    projectId={project.id} apply={apply} />);
  click("자동 편집기");
  screen.getByText("프로젝트 · 과슈 일러스트");
  expect(screen.queryByRole("button", { name: "아트 스타일 조합 고정" })).toBeNull();
  click("로컬 LLM");
  await screen.findByDisplayValue("local");
  click("캐릭터 후보 2개 받기");
  await screen.findByText("시계 수리공");
  expect(api.ideas).toHaveBeenCalledWith(project.id, expect.objectContaining({
    count: 2, version: 2, fixed: { style: "", palette: "", lighting: "" },
  }), expect.any(Function));
  click(/수리공/);
  click("프롬프트 적용");
  const prompt = apply.mock.calls[0][0].prompt;
  expect(prompt).toContain("A clock maker");
  expect(prompt).not.toMatch(/clay miniature|gouache|pine green|Soft light/);
});

function setup(restored: Job) {
  const snapshot: Snapshot = { project, jobs: [restored], paused: false };
  const settings = { modelDir: "", comfyPort: 8188, lmPort: 1234 };
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "snapshot").mockResolvedValue(snapshot);
  vi.spyOn(api, "history").mockResolvedValue([project, previous]);
  vi.spyOn(api, "settings").mockResolvedValue(settings);
  vi.spyOn(api, "diagnose").mockResolvedValue({ settings, ready: true, editReady: true, status: "READY", checks: [] });
  vi.spyOn(api, "references").mockResolvedValue([]);
  vi.spyOn(api, "preview").mockImplementation(async (_, batch) => [
    { prompt: batch.prompt, view: "", index: 0, seed: "5", selected: true },
  ]);
  return snapshot;
}

async function restore() {
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  click(/작업 대기열/);
  click("설정 불러오기");
}

it("preserves a legacy recipe and only strips its exact style line on explicit upgrade", async () => {
  setup(job);
  await restore();
  await screen.findByText(/기존 작업의 수동 문구 유지/);
  await screen.findByText("1 / 1건");
  expect(api.preview).toHaveBeenLastCalledWith(project.id, expect.objectContaining({
    prompt: legacy, projectStyle: false, version: 1,
  }));
  click("스타일 v2 자동 적용으로 변경");
  await screen.findByText("1 / 1건");
  expect(api.preview).toHaveBeenLastCalledWith(project.id, expect.objectContaining({
    prompt: "A keeper.", projectStyle: true, version: 2,
  }));
  const ref = { id: "ref", name: "keeper", width: 832, height: 1216, sha256: "hash" };
  expect(deriveDraft(job, ref)).toMatchObject({ version: 1, projectStyle: true, prompt: "" });
  expect(reuseDraft({ ...job, projectStyle: true, basePrompt: "Subject." })).toMatchObject({
    projectStyle: true, prompt: "Subject.",
  });
});

it("uses the restored style version for planning and automatic character sheets", async () => {
  const snapshot = setup({ ...job, basePrompt: "Subject.", projectStyle: true, referenceId: "ref", mode: "real" });
  vi.mocked(api.references).mockResolvedValue([{ id: "ref", name: "actor", width: 832, height: 1216, sha256: "hash" }]);
  vi.spyOn(api, "referenceImage").mockResolvedValue("data:image/png;base64,TEST");
  vi.spyOn(api, "automatic").mockResolvedValue(snapshot);
  vi.spyOn(api, "trends").mockResolvedValue([]);
  vi.spyOn(api, "models").mockResolvedValue(["local"]);
  vi.spyOn(api, "plan").mockResolvedValue({ summaryKo: "시계탑", promptEn: "Clock tower.", trendIds: [], conflicts: [] });
  await restore();
  await screen.findByText(/스타일 v1 자동 적용/);
  expect(screen.queryByText(/스타일 v2 자동 적용 · 과슈/)).toBeNull();
  click(/기획·트렌드/);
  click("모델 조회");
  await screen.findByDisplayValue("local");
  change("장면 설명", "시계탑");
  click(/모델로 영문/);
  await screen.findByText("시계탑", { selector: "p" });
  expect(api.plan).toHaveBeenCalledWith(project.id, expect.objectContaining({ version: 1, projectStyle: true }));
  click("제안 적용");
  await screen.findByAltText("선택한 참조 이미지");
  click("기준본 자동 제작 · 6장");
  await screen.findByRole("heading", { name: "작업 대기열" });
  expect(api.automatic).toHaveBeenCalledWith(project.id, "ref", 1, "5", false);
});

it("updates both active drafts when a common technique is saved", async () => {
  const snapshot = setup(job);
  const updated = { ...project, version: 3, style: { ...project.style, technique: choices.style[7][1] } };
  vi.spyOn(api, "save").mockImplementation(async () => {
    snapshot.project = updated;
    return updated;
  });
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  for (const kind of ["캐릭터", "배경"]) {
    click(kind);
    screen.getByText("스타일 v2 자동 적용 · 과슈 일러스트");
    change("프롬프트 영문 권장", kind + " subject");
  }
  click("프로젝트 설정");
  change("공통 화풍", choices.style[7][1]);
  click("스타일 v3 저장");
  await screen.findByText("스타일 v3 자동 적용 · 픽셀 아트");
  for (const kind of ["배경", "캐릭터"]) {
    click(kind);
    await screen.findByText("1 / 1건");
    expect(api.preview).toHaveBeenLastCalledWith(project.id, expect.objectContaining({
      version: 3, projectStyle: true, prompt: kind + " subject",
    }));
  }
});
