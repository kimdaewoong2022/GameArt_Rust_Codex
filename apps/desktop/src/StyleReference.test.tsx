import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import App from "./App";
import { api, type Job, type Project, type Snapshot } from "./api";
import { contentSamples, deriveDraft, editSamples, identitySamples, newDraft, styledIdentitySamples, stylePrompt } from "./plan";
import { applyProjectVersion, editorContext, ideaConstraints, initialRecipe, propose } from "./prompt/compose";
import { ProjectForm } from "./ProjectForm";
import { Viewer } from "./Viewer";

const style = { id: "style-id", name: "과슈.png", width: 840, height: 610, sha256: "a".repeat(64) };
const subject = { ...style, id: "subject-id", name: "등대.png", sha256: "b".repeat(64) };
const image = "data:image/png;base64,YWJj";
const subjectImage = "data:image/png;base64,eHl6";
const settings = { modelDir: "", comfyPort: 8188, lmPort: 1234 };
const p0: Project = { id: "studio", name: "해안 마을", genre: "항해", aspect: "16:9", version: 1,
  style: { palette: "", lighting: "", detail: "", exclusions: "", line: "" } };
const p1 = { ...p0, version: 2, style: { ...p0.style, styleReferenceId: style.id } };
const p2 = { ...p1, version: 3, style: { ...p1.style, secondaryStyleReferenceId: subject.id, paletteStrength: 60 } };
const job: Job = {
  id: "j", batchId: "batch", version: 2, projectStyle: true, styleReferenceId: style.id, mode: "real", state: "succeeded",
  kind: "character", view: "", seed: "5", width: 832, height: 1216, prompt: "A keeper. Use Image 1.", basePrompt: "A keeper.",
  attempt: 1, error: null, createdAt: 1, sequence: 1, latestReviewStatus: "approved",
  output: { width: 832, height: 1216, sha256: "hash", modelHash: "c", graphHash: "d", serverVersion: "local", elapsedMs: 42 },
};
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const change = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
let snapshot: Snapshot;

beforeEach(() => {
  snapshot = { project: p1, paused: false, jobs: [] };
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  vi.spyOn(api, "projects").mockImplementation(async () => [snapshot.project]);
  vi.spyOn(api, "settings").mockResolvedValue(settings);
  vi.spyOn(api, "diagnose").mockResolvedValue({ settings, ready: true, editReady: true, status: "READY", checks: [] });
  vi.spyOn(api, "snapshot").mockResolvedValue(snapshot);
  vi.spyOn(api, "references").mockResolvedValue([style, subject]);
  vi.spyOn(api, "referenceImage").mockImplementation(async (_, id) => id === style.id ? image : subjectImage);
  vi.spyOn(api, "preview").mockImplementation(async (_, batch) => [
    { prompt: batch.prompt, view: "", index: 0, seed: batch.seeds[0], selected: true },
  ]);
  vi.spyOn(api, "save").mockImplementation(async (_, input) => {
    snapshot.project = { ...snapshot.project, ...input, version: snapshot.project.version + 1 };
    return snapshot.project;
  });
  vi.spyOn(api, "image").mockResolvedValue(subjectImage);
  vi.spyOn(api, "enqueue").mockResolvedValue(snapshot);
  vi.spyOn(api, "history").mockResolvedValue([p1, p0]);
  vi.spyOn(api, "reviews").mockResolvedValue([{ actor: "A", checklist: [], notes: "", status: "approved", createdAt: 1 }]);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it("imports a project image with consent and only applies it when the revision is saved", async () => {
  snapshot.project = p0;
  vi.spyOn(api, "importReference").mockResolvedValue(style);
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  click("프로젝트 설정");
  fireEvent.change(screen.getByLabelText(/기준 화풍 이미지 선택 사항/), {
    target: { files: [new File(["abc"], style.name, { type: "image/png" })] },
  });
  const preview = await screen.findByAltText("등록할 참조 이미지");
  Object.defineProperties(preview, { naturalWidth: { value: style.width }, naturalHeight: { value: style.height } });
  fireEvent.load(preview);
  click("등록하고 사용");
  expect(api.importReference).not.toHaveBeenCalled();
  fireEvent.click(screen.getByLabelText(/AI 편집에 사용할 권한/));
  click("등록하고 사용");
  await screen.findByAltText("기준 화풍 이미지");
  expect(api.importReference).toHaveBeenCalledWith(p0.id, style.name, "YWJj", true);
  expect(api.save).not.toHaveBeenCalled();
  click("스타일 v2 저장");
  await screen.findByText("기준 화풍 이미지 · v2");
  expect(api.save).toHaveBeenCalledWith(p0.id, expect.objectContaining({ style: p1.style }));
  for (const kind of ["캐릭터", "배경"]) {
    click(kind);
    expect((await screen.findByAltText("기준 화풍 이미지")).getAttribute("src")).toBe(image);
    expect(screen.queryByText("동일 인물 유지")).toBeNull();
    click("예시 입력");
    await screen.findByText("1 / 1건");
    const batch = vi.mocked(api.preview).mock.calls.at(-1)![1];
    expect(batch).toMatchObject({ version: 2, projectStyle: true });
    expect(batch.referenceId).toBeFalsy();
    expect(JSON.stringify(batch)).not.toMatch(/style-id|YWJj/);
  }
});

it("uses edit readiness and memory mode for style-only images without taking over subject editing", async () => {
  vi.mocked(api.diagnose).mockResolvedValue({ settings, ready: true, editReady: false, lowMemoryEditReady: true,
    status: "READY", checks: [] });
  render(<App />);
  await screen.findByAltText("기준 화풍 이미지");
  click("배경");
  click("예시 입력");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "1건 화풍 참조 생성 요청" }));
  expect(api.enqueue).not.toHaveBeenCalled();
  screen.getByText("참조 편집 전 환경 점검 필요");
  click("저메모리");
  change("프로젝트 참조 이미지", subject.id);
  expect((await screen.findByAltText("선택한 참조 이미지")).getAttribute("src")).toBe(subjectImage);
  expect(screen.getByAltText("기준 화풍 이미지").getAttribute("src")).toBe(image);
  click("참조 해제");
  fireEvent.click(await screen.findByRole("button", { name: "1건 화풍 참조 생성 요청" }));
  await screen.findByRole("heading", { name: "작업 대기열" });
  expect(api.enqueue).toHaveBeenCalledWith(p1.id, expect.objectContaining({
    lowMemory: true, kind: "background", referenceId: undefined, version: 2, projectStyle: true,
  }));
});

it("reserves visual directions without adding random presets or IDs to text-only inputs", () => {
  expect(stylePrompt(p1.style)).toBe("");
  for (const kind of ["character", "background"] as const) {
    const draft = newDraft(p1, kind);
    const context = editorContext(draft, p1.style);
    const recipe = initialRecipe(p1.genre, kind);
    expect(context.reference).toBe(false);
    expect(ideaConstraints(draft, recipe, context)).toEqual({ style: "", palette: "", lighting: "" });
    expect(propose(draft, recipe, false, p1.style).patch.prompt).not.toMatch(/gouache|style-id|small accents/);
    expect(editorContext({ ...draft, referenceId: subject.id }, p1.style).targets).not.toContain("style");
  }
});

it("prevents submission on a missing image and allows removing it from settings", async () => {
  vi.mocked(api.referenceImage).mockRejectedValue("HASH_MISMATCH");
  render(<App />);
  await screen.findByText("HASH_MISMATCH");
  click("예시 입력");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "1건 화풍 참조 생성 요청" }));
  expect(api.enqueue).not.toHaveBeenCalled();
  click("프로젝트 설정");
  await screen.findByText("HASH_MISMATCH");
  click("스타일 v3 저장");
  expect(api.save).not.toHaveBeenCalled();
  click("기준 화풍 이미지 해제");
  click("스타일 v3 저장");
  await screen.findByRole("heading", { name: "작업실" });
  expect(snapshot.project.style.styleReferenceId).toBeUndefined();
  expect(screen.queryByAltText("기준 화풍 이미지")).toBeNull();
});

it("restores the historical style image after a project style change", async () => {
  snapshot.project = { ...p0, version: 3 };
  snapshot.jobs = [job];
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  expect(screen.queryByAltText("기준 화풍 이미지")).toBeNull();
  click(/작업 대기열/);
  click("설정 불러오기");
  await screen.findByAltText("기준 화풍 이미지");
  screen.getByText("기준 화풍 이미지 · v2");
  screen.getByDisplayValue(job.basePrompt!);
  click("스타일 v3 자동 적용으로 변경");
  expect(screen.queryByAltText("기준 화풍 이미지")).toBeNull();
});

it("shows each image and digest independently in review, history and output review", async () => {
  const both = { ...job, referenceId: subject.id };
  render(<Viewer job={both} snapshot={{ ...snapshot, jobs: [both] }} close={vi.fn()} reuse={vi.fn()} changed={vi.fn()} />);
  expect((await screen.findByAltText("참조 이미지")).getAttribute("src")).toBe(subjectImage);
  change("비교할 이미지", "style");
  expect((await screen.findByAltText("기준 화풍 이미지")).getAttribute("src")).toBe(image);
  click("생성 이력");
  await screen.findByText(style.sha256);
  screen.getByText(subject.sha256);
  click("시안 출력");
  screen.getByLabelText("기준 화풍 이미지 사용 권한");
  screen.getByLabelText("참조 이미지 사용 권한");
});

it("preselects an approved output in project settings and lets the user cancel or change it", async () => {
  snapshot.project = p0;
  snapshot.jobs = [{ ...job, styleReferenceId: undefined, version: 1 }];
  vi.spyOn(api, "deriveStyle").mockResolvedValue(style);
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  click(/작업 대기열/);
  click("검수");
  fireEvent.click(await screen.findByRole("button", { name: "프로젝트 기준 화풍으로 사용" }));
  expect(api.deriveStyle).toHaveBeenCalledWith(p0.id, job.id);
  await screen.findByAltText("기준 화풍 이미지");
  expect(screen.getByLabelText("기준 화풍 이미지")).toHaveProperty("value", style.id);
  expect(api.save).not.toHaveBeenCalled();
  click("취소");
  click("프로젝트 설정");
  await screen.findByRole("option", { name: /등대.png/ });
  expect(screen.getByLabelText("기준 화풍 이미지")).toHaveProperty("value", "");
  change("기준 화풍 이미지", subject.id);
  expect((await screen.findByAltText("기준 화풍 이미지")).getAttribute("src")).toBe(subjectImage);
  click("스타일 v2 저장");
  await screen.findByRole("heading", { name: "작업실" });
  expect(snapshot.project.style.styleReferenceId).toBe(subject.id);
});

it("does not register files before project creation", () => {
  render(<ProjectForm busy={false} onSave={vi.fn()} />);
  screen.getByText(/기준 화풍 이미지는 프로젝트를 만든 뒤/);
  expect(api.references).not.toHaveBeenCalled();
});

it("copies the image only from the selected revision and waits for an explicit save", async () => {
  const save = vi.fn();
  const current = { ...p0, version: 3 };
  vi.mocked(api.history).mockResolvedValue([current, p1, p0]);
  render(<ProjectForm project={current} busy={false} onSave={save} />);
  click("스타일 이력");
  await screen.findByLabelText("조회 버전");
  change("조회 버전", "2");
  await screen.findByText("기준 화풍 이미지 · v2");
  await screen.findByAltText("기준 화풍 이미지");
  click("스타일 v2을 편집창에 복사");
  expect(save).not.toHaveBeenCalled();
  expect(await screen.findByAltText("기준 화풍 이미지")).toHaveProperty("src", image);
  click("스타일 v4 저장");
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ style: p1.style }));
});

it("removes conflicting built-in style instructions when upgrading edits and deriving poses", () => {
  const referenceId = subject.id;
  for (const kind of ["character", "background"] as const) {
    const before = { ...newDraft(p0, kind), referenceId, prompt: editSamples[kind] };
    expect(applyProjectVersion(before, p0.style, p1).prompt).toBe(contentSamples[kind]);
    const manual = { ...before, prompt: before.prompt + " Keep the gold trim." };
    expect(applyProjectVersion(manual, p0.style, p1).prompt).toBe(manual.prompt);
  }
  const identity = { mode: "pose" as const, anchorId: referenceId, face: { x: 2, y: 4, size: 92 } };
  const pose = { ...newDraft(p0), referenceId, identity, prompt: identitySamples.pose };
  expect(applyProjectVersion(pose, p0.style, p1).prompt).toBe(styledIdentitySamples.pose);
  expect(deriveDraft({ ...job, identity, referenceId }, subject).prompt).toBe(styledIdentitySamples.pose);
});

it("keeps the original queue item on the image workflow when settings now have no style image", async () => {
  snapshot.project = { ...p0, version: 3 };
  snapshot.jobs = [{ ...job, state: "queued", output: null }];
  vi.mocked(api.diagnose).mockResolvedValue({ settings, ready: true, editReady: false, status: "READY", checks: [] });
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  click(/작업 대기열/);
  await screen.findByText(/다음 참조 편집 환경/);
  screen.getByText(/스타일 v2 · 화풍 이미지/);
});

it("saves two roles and a correction strength together, then applies the revision to both kinds", async () => {
  render(<App />);
  await screen.findByAltText("기준 화풍 이미지");
  click("프로젝트 설정");
  const secondary = await screen.findByRole("combobox", { name: "배경 화풍 이미지" });
  expect(within(secondary).getByRole("option", { name: /과슈.png/ })).toHaveProperty("disabled", true);
  change("배경 화풍 이미지", subject.id);
  expect(await screen.findByAltText("캐릭터 화풍 이미지")).toHaveProperty("src", image);
  expect(await screen.findByAltText("배경 화풍 이미지")).toHaveProperty("src", subjectImage);
  expect(screen.queryByRole("slider")).toBeNull();
  fireEvent.click(screen.getByLabelText("색상 팔레트 보정"));
  const slider = screen.getByRole("slider", { name: "강도" });
  expect(slider).toHaveProperty("value", "60");
  fireEvent.change(slider, { target: { value: "75" } });
  expect(api.save).not.toHaveBeenCalled();
  click("스타일 v3 저장");
  await screen.findByRole("heading", { name: "작업실" });
  expect(snapshot.project.style).toEqual({ ...p2.style, paletteStrength: 75, useStyleSwatches: true });
  for (const kind of ["캐릭터", "배경"]) {
    click(kind);
    expect(await screen.findByAltText("캐릭터 화풍 이미지")).toHaveProperty("src", image);
    expect(await screen.findByAltText("배경 화풍 이미지")).toHaveProperty("src", subjectImage);
    screen.getByText("팔레트 보정 75%");
    screen.getByText("그림의 일부만 참조");
    click("예시 입력");
    await screen.findByText("1 / 1건");
    const batch = vi.mocked(api.preview).mock.calls.at(-1)![1];
    expect(batch).toMatchObject({ version: 3, projectStyle: true });
    expect(JSON.stringify(batch)).not.toMatch(/style-id|subject-id|paletteStrength|useStyleSwatches/);
    expect(batch.referenceId).toBeFalsy();
  }
});

it("registers a second file with consent, updating both pickers without changing the first image", async () => {
  vi.mocked(api.references).mockResolvedValue([style]);
  vi.spyOn(api, "importReference").mockResolvedValue(subject);
  const save = vi.fn();
  render(<ProjectForm project={p1} busy={false} onSave={save} />);
  await screen.findByAltText("기준 화풍 이미지");
  fireEvent.change(screen.getByLabelText(/배경 화풍 이미지 선택 사항/), {
    target: { files: [new File(["xyz"], subject.name, { type: "image/png" })] },
  });
  const preview = await screen.findByAltText("등록할 참조 이미지");
  Object.defineProperties(preview, { naturalWidth: { value: subject.width }, naturalHeight: { value: subject.height } });
  fireEvent.load(preview);
  fireEvent.click(screen.getByLabelText(/AI 편집에 사용할 권한/));
  click("등록하고 사용");
  await screen.findByAltText("배경 화풍 이미지");
  expect(api.importReference).toHaveBeenCalledWith(p1.id, subject.name, "eHl6", true);
  expect(screen.getAllByRole("option", { name: /등대.png/ })).toHaveLength(2);
  expect(screen.getByAltText("캐릭터 화풍 이미지")).toHaveProperty("src", image);
  click("스타일 v3 저장");
  expect(save.mock.calls[0][0].style).toEqual({ ...p1.style, secondaryStyleReferenceId: subject.id, useStyleSwatches: true });
});

it("swaps roles then keeps the remaining single image and permits disabling correction independently", async () => {
  const save = vi.fn();
  render(<ProjectForm project={p2} busy={false} onSave={save} />);
  await screen.findByAltText("배경 화풍 이미지");
  click("역할 바꾸기");
  expect(await screen.findByAltText("캐릭터 화풍 이미지")).toHaveProperty("src", subjectImage);
  expect(await screen.findByAltText("배경 화풍 이미지")).toHaveProperty("src", image);
  click("캐릭터 화풍 이미지 해제");
  expect(await screen.findByAltText("기준 화풍 이미지")).toHaveProperty("src", image);
  expect(screen.getByRole("slider")).toHaveProperty("value", "60");
  fireEvent.click(screen.getByLabelText("색상 팔레트 보정"));
  click("스타일 v4 저장");
  expect(save.mock.calls[0][0].style).toEqual(p1.style);
  fireEvent.click(screen.getByLabelText("색상 팔레트 보정"));
  click("기준 화풍 이미지 해제");
  expect(screen.queryByLabelText("색상 팔레트 보정")).toBeNull();
  click("스타일 v4 저장");
  expect(save.mock.calls[1][0].style).toEqual(p0.style);
});

it("blocks a pair with the same file under separate IDs", async () => {
  vi.mocked(api.references).mockResolvedValue([style, { ...subject, sha256: style.sha256 }]);
  const save = vi.fn();
  render(<ProjectForm project={p2} busy={false} onSave={save} />);
  await screen.findByText(/서로 다른 그림/);
  click("스타일 v4 저장");
  expect(save).not.toHaveBeenCalled();
  click("배경 화풍 이미지 해제");
  click("스타일 v4 저장");
  expect(save.mock.calls[0][0].style).toEqual({ ...p1.style, paletteStrength: 60 });
});

it("blocks both workshop submission and saving when only the background example is missing", async () => {
  snapshot.project = p2;
  vi.mocked(api.referenceImage).mockImplementation(async (_, id) => {
    if (id === subject.id) throw new Error("HASH_MISMATCH");
    return image;
  });
  render(<App />);
  await screen.findByText(/HASH_MISMATCH/);
  click("예시 입력");
  click("실제 생성");
  expect(await screen.findByRole("button", { name: "1건 화풍 참조 생성 요청" })).toHaveProperty("disabled", true);
  click("프로젝트 설정");
  await screen.findByText(/HASH_MISMATCH/);
  click("스타일 v4 저장");
  expect(api.save).not.toHaveBeenCalled();
  click("배경 화풍 이미지 해제");
  click("스타일 v4 저장");
  await screen.findByRole("heading", { name: "작업실" });
  screen.getByText("팔레트 보정 60%");
  expect(screen.queryByAltText("배경 화풍 이미지")).toBeNull();
});

it("lets an approved background accompany a saved character reference", async () => {
  snapshot.jobs = [{ ...job, kind: "background" }];
  vi.spyOn(api, "deriveStyle").mockResolvedValue(subject);
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  click(/작업 대기열/);
  click("검수");
  fireEvent.click(await screen.findByRole("button", { name: "배경 화풍으로 함께 사용" }));
  expect(api.deriveStyle).toHaveBeenCalledWith(p1.id, job.id);
  expect(await screen.findByAltText("캐릭터 화풍 이미지")).toHaveProperty("src", image);
  expect(await screen.findByAltText("배경 화풍 이미지")).toHaveProperty("src", subjectImage);
  expect(api.save).not.toHaveBeenCalled();
  click("스타일 v3 저장");
  await screen.findByRole("heading", { name: "작업실" });
  expect(snapshot.project.style).toEqual({ ...p1.style, secondaryStyleReferenceId: subject.id, useStyleSwatches: true });
});

it("allows selecting an approved character after the background, keeping the first selection as the background", async () => {
  snapshot.project = { ...p1, style: { ...p1.style, styleReferenceId: subject.id } };
  snapshot.jobs = [job];
  vi.spyOn(api, "deriveStyle").mockResolvedValue(style);
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
  click(/작업 대기열/);
  click("검수");
  fireEvent.click(await screen.findByRole("button", { name: "캐릭터 화풍으로 함께 사용" }));
  expect(await screen.findByAltText("캐릭터 화풍 이미지")).toHaveProperty("src", image);
  expect(await screen.findByAltText("배경 화풍 이미지")).toHaveProperty("src", subjectImage);
  expect(screen.getByLabelText("그림의 일부만 참조")).toHaveProperty("checked", true);
  click("스타일 v3 저장");
  await screen.findByRole("heading", { name: "작업실" });
  expect(snapshot.project.style).toEqual({ ...p1.style, secondaryStyleReferenceId: subject.id, useStyleSwatches: true });
});

it("can disable swatches for a new pair, keep the correction, and clear the paired mode upon removal", async () => {
  const save = vi.fn();
  render(<ProjectForm project={p1} busy={false} onSave={save} />);
  await screen.findByAltText("기준 화풍 이미지");
  change("배경 화풍 이미지", subject.id);
  await screen.findByAltText("배경 화풍 이미지");
  const checkbox = screen.getByLabelText("그림의 일부만 참조");
  expect(checkbox).toHaveProperty("checked", true);
  fireEvent.click(checkbox);
  fireEvent.click(screen.getByLabelText("색상 팔레트 보정"));
  click("스타일 v3 저장");
  expect(save.mock.calls[0][0].style).toEqual({ ...p2.style, useStyleSwatches: false });
  fireEvent.click(checkbox);
  click("배경 화풍 이미지 해제");
  expect(screen.queryByLabelText("그림의 일부만 참조")).toBeNull();
  click("스타일 v3 저장");
  expect(save.mock.calls[1][0].style).toEqual({ ...p1.style, paletteStrength: 60 });
});

it("copies a stored swatch revision even when the current revision uses full images", async () => {
  const save = vi.fn();
  const current = { ...p2, version: 4 };
  const swatches = { ...p2, style: { ...p2.style, useStyleSwatches: true } };
  vi.mocked(api.history).mockResolvedValue([current, swatches, p1, p0]);
  render(<ProjectForm project={current} busy={false} onSave={save} />);
  expect(screen.getByLabelText("그림의 일부만 참조")).toHaveProperty("checked", false);
  click("스타일 이력");
  await screen.findByLabelText("조회 버전");
  change("조회 버전", "3");
  within(screen.getByRole("dialog")).getByText("그림의 일부만 참조");
  click("스타일 v3을 편집창에 복사");
  await screen.findByAltText("배경 화풍 이미지");
  expect(screen.getByLabelText("그림의 일부만 참조")).toHaveProperty("checked", true);
  click("스타일 v5 저장");
  expect(save.mock.calls[0][0].style).toEqual(swatches.style);
});

it("uses both stored images for comparison and shows the exact correction and rights evidence", async () => {
  const paired = { ...job, version: 3, secondaryStyleReferenceId: subject.id, paletteStrength: 60, useStyleSwatches: true };
  render(<Viewer job={paired} snapshot={{ ...snapshot, jobs: [paired] }} close={vi.fn()} reuse={vi.fn()} changed={vi.fn()} />);
  expect(await screen.findByAltText("캐릭터 화풍 이미지")).toHaveProperty("src", image);
  change("비교할 이미지", "secondaryStyle");
  expect(await screen.findByAltText("배경 화풍 이미지")).toHaveProperty("src", subjectImage);
  click("생성 이력");
  await screen.findByText(subject.sha256);
  screen.getByText(style.sha256);
  screen.getByText("화풍 이미지에서 추출 · 60%");
  screen.getByText("그림의 일부만 참조");
  click("시안 출력");
  screen.getByLabelText("캐릭터 화풍 이미지 사용 권한");
  screen.getByLabelText("배경 화풍 이미지 사용 권한");
});

it("copies the complete pair and correction setting from history, without leaking them into editor text", async () => {
  const save = vi.fn();
  const current = { ...p0, version: 4 };
  vi.mocked(api.history).mockResolvedValue([current, p2, p1, p0]);
  render(<ProjectForm project={current} busy={false} onSave={save} />);
  click("스타일 이력");
  await screen.findByLabelText("조회 버전");
  change("조회 버전", "3");
  await screen.findByAltText("배경 화풍 이미지");
  screen.getByText("팔레트 보정 60%");
  click("스타일 v3을 편집창에 복사");
  await screen.findByAltText("배경 화풍 이미지");
  expect(screen.getByRole("slider")).toHaveProperty("value", "60");
  expect(screen.getByLabelText("그림의 일부만 참조")).toHaveProperty("checked", false);
  click("스타일 v5 저장");
  expect(save.mock.calls[0][0].style).toEqual(p2.style);
  expect(stylePrompt(p2.style)).toBe("");
  const draft = newDraft(p2);
  const recipe = initialRecipe(p2.genre, draft.kind);
  expect(ideaConstraints(draft, recipe, editorContext(draft, p2.style))).toEqual({ style: "", palette: "", lighting: "" });
  expect(propose(draft, recipe, false, p2.style).patch.prompt).not.toMatch(/style-id|subject-id|60%/);
});
