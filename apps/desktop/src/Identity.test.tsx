import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { api, type Job, type Project, type Reference } from "./api";
import App from "./App";
import { Viewer } from "./Viewer";
import { Gallery, Queue } from "./Results";
import { identitySize, identityWarning } from "./IdentityEditor";
import { buildBatch, deriveDraft, editSamples, expressionViews, identitySamples, poseViews, reuseDraft, updateReference } from "./plan";
import { editorContext, initialRecipe, propose } from "./prompt/compose";

const project: Project = { id: "pid", name: "항해", version: 1, aspect: "16:9", genre: "RPG",
  style: { line: "", lighting: "", exclusions: "", detail: "", palette: "" } };
const ref: Reference = { id: "anchor", name: "경비병.png", width: 832, height: 1216, sha256: "a".repeat(64), parentJobId: "original" };
const face = { x: 288, y: 24, size: 240 };
const regions = [{ x: 250, y: 300, w: 500, h: 400 }];
const base: Job = {
  id: "original", batchId: "base", version: 1, width: ref.width, height: ref.height, kind: "character",
  state: "succeeded", mode: "real", createdAt: 1, seed: "15", sequence: 1, attempt: 1, error: null,
  view: "", prompt: "One adult scout.", latestReviewStatus: "approved",
  output: { width: ref.width, height: ref.height, modelHash: "", graphHash: "", sha256: ref.sha256, elapsedMs: 42, serverVersion: "" },
  locks: { face: "green eyes", hair: "brown", colors: "red", outfit: "red coat", ornaments: "gold trim", equipment: "goggles" },
};
const edited: Job = { ...base, id: "edited", referenceId: ref.id, parentJobId: base.id, createdAt: 2,
  identity: { anchorId: ref.id, mode: "outfit", face, regions }, basePrompt: "A blue shirt.",
  identityMatch: { x: 300, y: 28, size: 228 }, identityScore: 64, latestReviewStatus: null,
  quality: "수동 검수 필요 · 눈매 · 유사도 지표 64/100" };
const snapshot = { project, jobs: [base, edited], paused: false };
const wardrobe: Job = { ...edited, latestReviewStatus: "approved", locks: { face: "green eyes", hair: "brown", equipment: "goggles" } };
const clothesRef: Reference = { ...ref, id: "clothes", parentJobId: wardrobe.id, name: "파란 셔츠.png" };
const running: Job = { ...wardrobe, id: "running", referenceId: clothesRef.id, parentJobId: wardrobe.id,
  identity: { mode: "pose", anchorId: clothesRef.id, face: wardrobe.identityMatch! },
  view: poseViews[1], basePrompt: identitySamples.pose, identityMatch: { x: 265, y: 34, size: 200 } };
const poseRef: Reference = { ...clothesRef, id: "pose", parentJobId: running.id, name: "달리기.png" };
const smiling: Job = { ...running, id: "smiling", referenceId: poseRef.id, parentJobId: running.id,
  identity: { mode: "expression", anchorId: poseRef.id, face: running.identityMatch! },
  view: expressionViews[0], basePrompt: identitySamples.expression };
const settings = { modelDir: "", comfyPort: 8188, lmPort: 1234 };
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const src = "data:image/png;base64,YWJj";

beforeEach(() => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  vi.spyOn(api, "settings").mockResolvedValue(settings);
  vi.spyOn(api, "diagnose").mockResolvedValue({ settings, checks: [], ready: true, editReady: true, status: "READY" });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "snapshot").mockResolvedValue(snapshot);
  vi.spyOn(api, "image").mockResolvedValue(src);
  vi.spyOn(api, "references").mockResolvedValue([ref]);
  vi.spyOn(api, "referenceImage").mockResolvedValue(src);
  vi.spyOn(api, "reviews").mockResolvedValue([]);
  vi.spyOn(api, "preview").mockImplementation(async (_, b) => b.views.map((view, index) =>
    ({ view, index, prompt: b.prompt, seed: b.seeds[0], selected: true })));
  vi.spyOn(api, "enqueue").mockResolvedValue(snapshot);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

async function loaded(alt: string) {
  const image = await screen.findByAltText(alt);
  Object.defineProperties(image, { naturalWidth: { value: ref.width }, naturalHeight: { value: ref.height } });
  fireEvent.load(image);
  return image;
}

async function enter() {
  render(<App />);
  fireEvent.change(await screen.findByLabelText("프로젝트 참조 이미지"), { target: { value: ref.id } });
  await loaded("선택한 참조 이미지");
}

it("pins the selected anchor, reuses its last face crop, and sends both poses with the adjusted face", async () => {
  await enter();
  click("포즈 변경");
  expect(screen.getByLabelText("프로젝트 참조 이미지")).toHaveProperty("disabled", true);
  expect(screen.queryByText("기준본 자동 제작 · 6장")).toBeNull();
  expect(screen.queryByText("3면도 선택")).toBeNull();
  await loaded("동일 인물의 얼굴 영역 선택");
  expect(screen.getByLabelText("모델에 적용할 얼굴 참조").getAttribute("viewBox")).toBe("288 24 240 240");
  fireEvent.change(screen.getByLabelText("가로 위치"), { target: { value: "295" } });
  click("달리기");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "2건 참조 편집 요청" }));
  expect(api.enqueue).toHaveBeenCalledWith(project.id, expect.objectContaining({
    referenceId: ref.id, parentJobId: base.id, locks: base.locks, views: poseViews,
    identity: { mode: "pose", anchorId: ref.id, face: { ...face, x: 295 } },
  }));
});

it("releases only the original clothing locks, supports outfit regions, and restores the other mode", async () => {
  await enter();
  click("예시 입력");
  expect(screen.getByDisplayValue(editSamples.character)).toBeTruthy();
  click("의상 변경");
  expect(screen.queryByDisplayValue("red coat")).toBeNull();
  expect(screen.getByDisplayValue("green eyes")).toHaveProperty("readOnly", true);
  expect(screen.getByLabelText(/편집 프롬프트/)).toHaveProperty("value", "");
  fireEvent.click(screen.getByText(/의상 편집 영역 · 선택 사항/));
  const area = (await loaded("의상을 바꿀 영역 선택")).parentElement!;
  area.setPointerCapture = vi.fn();
  vi.spyOn(area, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 300));
  fireEvent.pointerDown(area, { pointerId: 1, button: 0, clientX: 50, clientY: 90 });
  fireEvent.pointerUp(area, { pointerId: 1, clientX: 150, clientY: 210 });
  click("자동 편집기");
  expect(screen.queryByText("원본 유지")).toBeNull();
  fireEvent.change(screen.getByLabelText("의상"), { target: { value: "7" } });
  click("프롬프트 적용");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "1건 참조 편집 요청" }));
  const batch = vi.mocked(api.enqueue).mock.calls[0][1];
  expect(batch.views).toEqual([""]);
  expect(batch.identity).toEqual({ mode: "outfit", anchorId: ref.id, face, regions });
  expect(batch.prompt).toContain("windbreaker");
  expect(batch.prompt).not.toContain("Keep the exact same");
  expect(batch.locks).toEqual({ face: "green eyes", hair: "brown", equipment: "goggles" });
  await screen.findByRole("heading", { name: "작업 대기열" });
  click("작업실");
  await loaded("선택한 참조 이미지");
  click("포즈 변경");
  expect(screen.queryByText(/의상 편집 영역 · 선택 사항/)).toBeNull();
  expect(screen.getByDisplayValue("red coat")).toHaveProperty("readOnly", true);
  expect(screen.getByDisplayValue(identitySamples.pose)).toBeTruthy();
  click("일반 편집");
  expect(screen.getByLabelText("프로젝트 참조 이미지")).toHaveProperty("disabled", false);
});

it("keeps the original reference for revisions and settings reuse, including imported anchors", () => {
  expect(deriveDraft({ ...running, parentJobId: null, referenceId: ref.id,
    identity: { mode: "pose", anchorId: ref.id, face } }, { ...ref, parentJobId: null }).parentJobId).toBeNull();
  expect(deriveDraft(edited)).toMatchObject({ revisionOf: edited.id, identity: edited.identity, referenceId: ref.id });
  const draft = reuseDraft(edited);
  expect(updateReference(draft, base, undefined).identity).toBeUndefined();
  expect(buildBatch(draft)).toMatchObject({ prompt: "A blue shirt.", identity: edited.identity });
  expect(buildBatch({ ...draft, referenceId: "other" })).toMatch(/기준본/);
  expect(buildBatch({ ...draft, views: [poseViews[0]] })).toMatch(/포즈/);
  expect(editorContext(draft).targets).toEqual(["outfit"]);
  expect(propose(draft, initialRecipe("", "character"), true).patch.prompt).toContain("Change only the clothing");
  expect(identityWarning({ ...draft, prompt: editSamples.character })).toMatch(/의상/);
});

it("promotes the approved outfit and never puts the previous clothes back into the pose", async () => {
  vi.mocked(api.snapshot).mockResolvedValue({ ...snapshot, jobs: [base, wardrobe] });
  vi.mocked(api.reviews).mockResolvedValue([{ actor: "qa", createdAt: 42, status: "approved", notes: "", checklist: [] }]);
  vi.spyOn(api, "derive").mockResolvedValue(clothesRef);
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /이미지 검수/ }));
  fireEvent.click(await screen.findByRole("button", { name: "동일 인물 · 의상 변경 시드 15 검수" }));
  fireEvent.click(await screen.findByRole("button", { name: "기준본으로 파생 제작" }));
  await loaded("선택한 참조 이미지");
  expect(api.derive).toHaveBeenCalledWith(project.id, wardrobe.id);
  expect(screen.getByLabelText("프로젝트 참조 이미지")).toHaveProperty("value", clothesRef.id);
  expect(screen.getByRole("button", { name: "포즈 변경" }).getAttribute("aria-pressed")).toBe("true");
  const field = screen.getByLabelText(/편집 프롬프트/);
  expect(field).toHaveProperty("value", identitySamples.pose);
  click("의상 변경");
  fireEvent.change(field, { target: { value: "A yellow knit sweater." } });
  click("포즈 변경");
  expect(field).toHaveProperty("value", identitySamples.pose);
  expect(screen.queryByDisplayValue("red coat")).toBeNull();
  click("의상 변경");
  expect(field).toHaveProperty("value", "A yellow knit sweater.");
  click("포즈 변경");
  fireEvent.click(await screen.findByRole("button", { name: "1건 참조 편집 요청" }));
  expect(api.enqueue).toHaveBeenCalledWith(project.id, expect.objectContaining({
    referenceId: clothesRef.id, parentJobId: wardrobe.id, locks: wardrobe.locks, views: [poseViews[0]],
    identity: { mode: "pose", anchorId: clothesRef.id, face: wardrobe.identityMatch },
  }));
});

it("uses the wardrobe for full-body expressions with a fixed feather and separate text and selections", async () => {
  vi.mocked(api.snapshot).mockResolvedValue({ ...snapshot, jobs: [base, wardrobe] });
  vi.mocked(api.references).mockResolvedValue([ref, clothesRef]);
  render(<App />);
  fireEvent.change(await screen.findByLabelText("프로젝트 참조 이미지"), { target: { value: clothesRef.id } });
  await loaded("선택한 참조 이미지");
  click("포즈 변경");
  click("달리기");
  click("표정 변경");
  await loaded("동일 인물의 얼굴 영역 선택");
  const preview = screen.getByLabelText("모델에 적용할 얼굴 참조");
  expect(preview.getAttribute("viewBox")).toBe("300 28 228 228");
  expect(preview.querySelector("ellipse")?.getAttribute("cy")).toBe("600");
  expect(preview.querySelector("ellipse")?.getAttribute("ry")).toBe("300");
  expect(screen.getByDisplayValue(identitySamples.expression)).toBeTruthy();
  expect(screen.queryByText("얼굴·어깨 영역 고정")).toBeNull();
  click("찡그림");
  click("포즈 변경");
  expect(screen.getByRole("button", { name: "달리기" }).getAttribute("aria-pressed")).toBe("true");
  click("표정 변경");
  click("실제 생성");
  fireEvent.click(await screen.findByRole("button", { name: "2건 참조 편집 요청" }));
  const batch = vi.mocked(api.enqueue).mock.calls[0][1];
  expect(batch).toMatchObject({ width: 832, height: 1216, views: expressionViews.slice(0, 2), locks: wardrobe.locks,
    referenceId: clothesRef.id, parentJobId: wardrobe.id, identity: { mode: "expression", anchorId: clothesRef.id, face: wardrobe.identityMatch } });
  expect(batch).not.toHaveProperty("portraitCrop");
  expect(batch).not.toHaveProperty("faceMask");
});

it("uses the exact approved pose as a reference only for expressions", async () => {
  vi.mocked(api.snapshot).mockResolvedValue({ ...snapshot, jobs: [base, wardrobe, running] });
  vi.mocked(api.reviews).mockResolvedValue([{ actor: "qa", createdAt: 42, status: "approved", notes: "", checklist: [] }]);
  vi.spyOn(api, "deriveExpression").mockResolvedValue(poseRef);
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /이미지 검수/ }));
  fireEvent.click(await screen.findByRole("button", { name: "동일 인물 · 달리기 시드 15 검수" }));
  fireEvent.click(await screen.findByRole("button", { name: "이 포즈로 표정 변경" }));
  await loaded("선택한 참조 이미지");
  expect(api.deriveExpression).toHaveBeenCalledWith(project.id, running.id);
  expect(screen.getByRole("button", { name: "포즈 변경" })).toHaveProperty("disabled", true);
  expect(screen.getByRole("button", { name: "의상 변경" })).toHaveProperty("disabled", true);
  fireEvent.click(await screen.findByRole("button", { name: "3건 참조 편집 요청" }));
  expect(api.enqueue).toHaveBeenCalledWith(project.id, expect.objectContaining({
    views: expressionViews, prompt: identitySamples.expression, referenceId: poseRef.id, parentJobId: running.id,
    identity: { mode: "expression", anchorId: poseRef.id, face: running.identityMatch },
  }));
});

it("starts the next pose from the saved outfit, leaves expression settings reusable and projects missing matches", () => {
  const jobs = [base, wardrobe, running, smiling];
  for (const job of [running, smiling]) {
    expect(deriveDraft(job, clothesRef, jobs)).toMatchObject({ parentJobId: wardrobe.id, referenceId: clothesRef.id,
      locks: wardrobe.locks, identity: running.identity, prompt: identitySamples.pose, views: [running.view] });
  }
  const settings = reuseDraft(smiling);
  expect(buildBatch(settings)).toMatchObject({ identity: smiling.identity, views: [smiling.view], parentJobId: running.id });
  expect(propose(settings, initialRecipe("RPG", "character"), false).patch.prompt).toBe(identitySamples.expression);
  expect(propose({ ...settings, views: [""], prompt: "A broad grin." },
    initialRecipe("RPG", "character"), false).patch.prompt).toBe("A broad grin.\n" + identitySamples.expression);
  expect(buildBatch({ ...settings, views: [poseViews[0]] })).toMatch(/표정/);
  const small = { ...clothesRef, width: 624, height: 912 };
  const draft = deriveDraft({ ...wardrobe, identityMatch: undefined }, small, jobs, ref);
  expect(draft.identity?.face).toEqual({ x: 216, y: 18, size: 180 });
});

it("compares a pose-based expression to the current pose and the first face in their own coordinate systems", async () => {
  render(<Viewer snapshot={{ ...snapshot, jobs: [base, wardrobe, running, smiling] }} job={smiling}
    close={vi.fn()} changed={vi.fn()} reuse={vi.fn()} />);
  expect((await screen.findByLabelText("포즈 기준본 얼굴")).getAttribute("width")).toBe("200");
  expect(api.referenceImage).toHaveBeenCalledWith(project.id, poseRef.id);
  fireEvent.change(screen.getByLabelText("비교할 이미지"), { target: { value: "original" } });
  expect((await screen.findByLabelText("최초 기준본 얼굴")).getAttribute("width")).toBe("240");
  expect(api.referenceImage).toHaveBeenCalledWith(project.id, ref.id);
  click("생성 이력");
  await screen.findByText("얼굴 검수 · 최초 기준본");
  expect(screen.getByText("동일 인물 유지 · 표정 변경")).toBeTruthy();
});

it("rounds imported images to a compatible multiple of 16 and rejects impossible aspects", () => {
  const source = { ...ref, face };
  expect(identitySize(source, false)).toEqual({ width: 832, height: 1216 });
  expect(identitySize(source, true)).toEqual({ width: 624, height: 912 });
  expect(identitySize({ ...source, width: 90, height: 960 }, false)).toBeUndefined();
  const { width, height } = identitySize({ ...source, width: 659, height: 1000 }, false)!;
  expect(width % 16 + height % 16).toBe(0);
  expect(Math.abs(width * 1000 / (height * 659) - 1)).toBeLessThanOrEqual(.03);
});

it("compares matched face crops, overlays the reference, and marks outfit edits on the full body", async () => {
  render(<Viewer snapshot={snapshot} job={edited} close={vi.fn()} changed={vi.fn()} reuse={vi.fn()} />);
  await screen.findByLabelText("최초 기준본 얼굴");
  expect(screen.getByLabelText("생성 결과 얼굴").getAttribute("width")).toBe("228");
  expect(screen.getByText("자동 검사 · " + edited.quality)).toBeTruthy();
  fireEvent.click(screen.getByLabelText("겹쳐 보기"));
  expect(screen.getByLabelText("비교본 불투명도")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("비교할 이미지"), { target: { value: "reference" } });
  fireEvent.click(screen.getByLabelText("의상 편집 범위 표시"));
  expect(screen.getByLabelText("의상 편집 범위").querySelector("rect")?.getAttribute("width")).toBe("416");
  expect(screen.getByAltText("검수 이미지")).toBeTruthy();
});

it("routes failed checks to the queue and gallery and filters dedicated edits", async () => {
  const props = { snapshot, workshop: vi.fn(), open: vi.fn(), move: vi.fn() };
  const { unmount } = render(<Queue {...props} busy={false} perform={vi.fn()} reuse={vi.fn()} />);
  click("확인 필요 1");
  expect(screen.getByText("자동 검사 · " + edited.quality)).toBeTruthy();
  unmount();
  render(<Gallery {...props} />);
  click("동일 인물 유지 1");
  expect(screen.getByText(edited.quality!)).toBeTruthy();
  expect(screen.getAllByText("동일 인물 · 의상 변경")).toHaveLength(1);
  await screen.findByRole("option", { name: /경비병/ });
});

it("keeps passed face checks separate from automated six-view checks and approved jobs", async () => {
  const quality = "얼굴 비교 통과 · 유사도 지표 91/100";
  const jobs = [
    { ...base, quality: "기초 검사 통과", latestReviewStatus: null },
    { ...edited, quality, identityScore: 91 },
    { ...edited, id: "approved", quality, latestReviewStatus: "approved" as const },
  ];
  render(<Gallery snapshot={{ ...snapshot, jobs }} open={vi.fn()} move={vi.fn()} workshop={vi.fn()} />);
  click("얼굴 비교 통과 · 미검수 1");
  expect(screen.getAllByText(quality)).toHaveLength(1);
  expect(screen.queryByText("기초 검사 통과")).toBeNull();
  click("동일 인물 유지 2");
  expect(screen.getAllByText(quality)).toHaveLength(2);
  await screen.findByRole("option", { name: /경비병/ });
});
