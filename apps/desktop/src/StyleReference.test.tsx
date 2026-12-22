import { cleanup, fireEvent, render, screen } from "@testing-library/react";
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
