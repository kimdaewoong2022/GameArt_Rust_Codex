import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import App from "./App";
import { api, type Job, type Project, type Reference } from "./api";
import { editSamples, memoryDraft, newDraft, variants } from "./plan";
import { Viewer } from "./Viewer";

const project: Project = {
  id: "studio", version: 1, name: "항구", genre: "", aspect: "16:9",
  style: { palette: "", lighting: "", detail: "", exclusions: "", line: "" },
};
const settings = { modelDir: "", comfyPort: 8188, lmPort: 1234 };
const reference: Reference = { id: "input", name: "등대.png", width: 800, height: 600, sha256: "a".repeat(64) };
const src = "data:image/png;base64,YWJj";
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const selectFile = (file: File) => fireEvent.change(screen.getByLabelText(/참조 이미지 선택 사항/), {
  target: { files: [file] },
});

beforeEach(() => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "settings").mockResolvedValue(settings);
  vi.spyOn(api, "diagnose").mockResolvedValue({ settings, ready: true, editReady: true, status: "READY", checks: [] });
  vi.spyOn(api, "snapshot").mockResolvedValue({ project, paused: false, jobs: [] });
  vi.spyOn(api, "references").mockResolvedValue([]);
  vi.spyOn(api, "importReference").mockResolvedValue(reference);
  vi.spyOn(api, "referenceImage").mockResolvedValue(src);
  vi.spyOn(api, "preview").mockImplementation(async (_, batch) => batch.views.map((view, index) =>
    ({ index, view, prompt: batch.prompt, seed: batch.seeds[0], selected: true })));
  vi.spyOn(api, "enqueue").mockResolvedValue({ project, paused: false, jobs: [] });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("requires consent after preview and sends only a registered reference ID with all selected views", async () => {
  let finishList!: (value: Reference[]) => void;
  vi.mocked(api.references).mockReturnValueOnce(new Promise(resolve => { finishList = resolve; }));
  render(<App />);
  await screen.findByText("파일 선택");
  selectFile(new File(["abc"], reference.name, { type: "image/png" }));
  const image = await screen.findByAltText("등록할 참조 이미지");
  expect(image.getAttribute("src")).toBe(src);
  // jsdom doesn't decode images. Supply the natural dimensions reported by WebView2.
  Object.defineProperties(image, { naturalWidth: { value: 800 }, naturalHeight: { value: 600 } });
  fireEvent.load(image);
  click("등록하고 사용");
  expect(api.importReference).not.toHaveBeenCalled();
  fireEvent.click(screen.getByLabelText(/AI 편집에 사용할 권한/));
  click("등록하고 사용");
  await screen.findByAltText("선택한 참조 이미지");
  await act(async () => finishList([]));
  expect(screen.getByRole("option", { name: /등대.png/ })).toBeTruthy();
  expect(api.importReference).toHaveBeenCalledWith(project.id, reference.name, "YWJj", true);
  expect(api.referenceImage).toHaveBeenCalledWith(project.id, reference.id);
  click("예시 입력");
  click("3면도 선택");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "3건 참조 편집 요청" }));
  await screen.findByRole("heading", { name: "작업 대기열" });
  const batch = vi.mocked(api.enqueue).mock.calls[0][1];
  expect(batch).toMatchObject({ referenceId: reference.id, mode: "real", prompt: editSamples.character });
  expect(batch.views).toHaveLength(3);
  expect(JSON.stringify(batch)).not.toContain("YWJj");
});

it("keeps the front reference and generates only the profile and rear on request", async () => {
  vi.mocked(api.references).mockResolvedValue([reference]);
  render(<App />);
  fireEvent.change(await screen.findByLabelText("프로젝트 참조 이미지"), { target: { value: reference.id } });
  await screen.findByAltText("선택한 참조 이미지");
  click("측면·후면만");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "2건 참조 편집 요청" }));
  expect(api.enqueue).toHaveBeenCalledWith(project.id, expect.objectContaining({
    views: [variants.character[2][1], variants.character[3][1]], mirrorRear: true, referenceId: reference.id,
  }));
});

it("uses the selected edit profile for automatic production", async () => {
  vi.mocked(api.references).mockResolvedValue([reference]);
  vi.mocked(api.diagnose).mockResolvedValue({ settings, ready: true, editReady: false,
    lowMemoryEditReady: true, status: "READY", checks: [] });
  const automatic = vi.spyOn(api, "automatic").mockResolvedValue({ project, paused: false, jobs: [] });
  render(<App />);
  fireEvent.change(await screen.findByLabelText("프로젝트 참조 이미지"), { target: { value: reference.id } });
  await screen.findByAltText("선택한 참조 이미지");
  click("실제 생성");
  click("기준본 자동 제작 · 6장");
  expect(automatic).not.toHaveBeenCalled();
  click("저메모리");
  screen.getByText(/전신 624×912 .*표정 768×768 .*0.5MP/);
  click("기준본 자동 제작 · 6장");
  await screen.findByRole("heading", { name: "작업 대기열" });
  expect(automatic).toHaveBeenCalledExactlyOnceWith(project.id, reference.id, project.version, expect.any(String), true);
});

it("maps paired presets and preserves custom dimensions and reference edits", () => {
  const draft = newDraft(project, "background", true);
  expect(draft).toMatchObject({ width: 960, height: 544, lowMemory: true });
  expect(memoryDraft(draft, false)).toMatchObject({ width: 1280, height: 720, lowMemory: false });
  const manual = { ...draft, width: 640, height: 640, referenceId: reference.id, prompt: "Keep the face" };
  const changed = memoryDraft(manual, false);
  expect(changed.batchId).not.toBe(draft.batchId);
  expect(changed).toEqual({ ...manual, lowMemory: false, batchId: changed.batchId });
});

it("discards late image data from an earlier selection", async () => {
  vi.mocked(api.references).mockResolvedValue([reference, { ...reference, id: "other", name: "섬.png" }]);
  let finishImage!: (value: string) => void;
  vi.mocked(api.referenceImage).mockReturnValueOnce(new Promise(resolve => { finishImage = resolve; }));
  render(<App />);
  const select = await screen.findByLabelText("프로젝트 참조 이미지");
  fireEvent.change(select, { target: { value: reference.id } });
  fireEvent.change(select, { target: { value: "other" } });
  await screen.findByAltText("선택한 참조 이미지");
  await act(async () => finishImage("data:image/png;base64,MTIz"));
  expect(screen.getByAltText("선택한 참조 이미지").getAttribute("src")).toBe(src);
});

it("reuses an image for backgrounds, checks edit readiness separately, and returns to text on removal", async () => {
  vi.mocked(api.references).mockResolvedValue([reference]);
  vi.mocked(api.diagnose).mockResolvedValue({ settings, ready: true, editReady: false, status: "READY", checks: [] });
  render(<App />);
  await screen.findByText("문구 생성 환경 준비됨");
  await screen.findByText("파일 선택");
  click("배경");
  fireEvent.change(await screen.findByLabelText("프로젝트 참조 이미지"), { target: { value: reference.id } });
  await screen.findByAltText("선택한 참조 이미지");
  click("예시 입력");
  expect(screen.getByDisplayValue(editSamples.background)).toBeTruthy();
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "1건 참조 편집 요청" }));
  expect(api.enqueue).not.toHaveBeenCalled();
  click("참조 해제");
  fireEvent.click(await screen.findByRole("button", { name: "1건 생성 요청" }));
  expect(vi.mocked(api.enqueue).mock.calls[0][1].referenceId).toBeUndefined();
});

it("keeps the original selection after a bad replacement and blocks an unreadable input", async () => {
  vi.mocked(api.references).mockResolvedValue([reference]);
  vi.mocked(api.referenceImage).mockRejectedValue("HASH_MISMATCH");
  render(<App />);
  fireEvent.change(await screen.findByLabelText("프로젝트 참조 이미지"), { target: { value: reference.id } });
  await screen.findByText("HASH_MISMATCH");
  selectFile(new File(["abc"], "bad.gif", { type: "image/gif" }));
  await screen.findByText(/16 MiB 이하/);
  click("취소");
  expect(api.importReference).not.toHaveBeenCalled();
  click("예시 입력");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "1건 참조 편집 요청" }));
  expect(api.enqueue).not.toHaveBeenCalled();
});

it("compares an edited output to the reference and shows the saved PNG digest", async () => {
  const job: Job = {
    id: "result", batchId: "group", mode: "real", kind: "background", version: 1, referenceId: reference.id, lowMemory: true,
    width: 1280, height: 720, prompt: editSamples.background, view: "", seed: "12", state: "succeeded",
    sequence: 1, attempt: 1, createdAt: 1, error: null, output: {
      width: 1280, height: 720, sha256: "b", modelHash: "c", graphHash: "d", serverVersion: "local", elapsedMs: 42,
    },
  };
  vi.mocked(api.references).mockResolvedValue([reference]);
  vi.spyOn(api, "reviews").mockResolvedValue([]);
  vi.spyOn(api, "image").mockResolvedValue("data:image/png;base64,eHl6");
  render(<Viewer snapshot={{ project, jobs: [job], paused: false }} job={job}
    close={vi.fn()} changed={vi.fn()} reuse={vi.fn()} />);
  expect((await screen.findByAltText("참조 이미지")).getAttribute("src")).toBe(src);
  fireEvent.click(screen.getByLabelText("겹쳐 보기"));
  expect(screen.getByLabelText("비교본 불투명도")).toBeTruthy();
  click("생성 이력");
  screen.getByText("저메모리");
  await screen.findByText(reference.sha256);
});

it("compares the exact retry with its original and hides trashed siblings", async () => {
  const job: Job = {
    id: "original", batchId: "set", mode: "real", kind: "character", version: 1,
    width: 832, height: 1216, prompt: "profile", view: "profile", seed: "12", state: "succeeded",
    sequence: 1, attempt: 1, createdAt: 1, error: null, quality: "재생성 등록 · 구도", output: {
      width: 832, height: 1216, sha256: "b", modelHash: "c", graphHash: "d", serverVersion: "local", elapsedMs: 42,
    },
  };
  const retry = { ...job, id: "second", seed: "13", retryOf: job.id, quality: "기초 검사 통과" };
  vi.spyOn(api, "reviews").mockResolvedValue([]);
  vi.spyOn(api, "image").mockResolvedValue(src);
  const show = (current: Job, jobs: Job[]) => <Viewer key={current.id} snapshot={{ project, jobs, paused: false }}
    job={current} close={vi.fn()} changed={vi.fn()} reuse={vi.fn()} />;
  const { rerender } = render(show(job, [job, retry]));
  expect(screen.getByText("자동 검사 · 재생성 등록 · 구도")).toBeTruthy();
  expect(screen.getByRole("option", { name: /자동 재생성 결과/ }).getAttribute("value")).toBe(retry.id);
  fireEvent.change(screen.getByLabelText("비교할 이미지"), { target: { value: retry.id } });
  await screen.findByAltText("비교 이미지");
  rerender(show(retry, [job, retry]));
  expect(screen.getByRole("option", { name: /재생성 전 원본/ }).getAttribute("value")).toBe(job.id);
  rerender(show(retry, [{ ...job, trashedAt: 10 }, retry]));
  expect(screen.queryByRole("option", { name: /재생성 전 원본/ })).toBeNull();
  await screen.findByAltText("검수 이미지");
});
