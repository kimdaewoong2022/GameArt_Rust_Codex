import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { api, type Job, type Project, type Snapshot } from "./api";
import { expressionViews, rearView, successful } from "./plan";
import App from "./App";

const project: Project = {
  id: "studio", version: 1, name: "항구", genre: "", aspect: "16:9",
  style: { palette: "", lighting: "", detail: "", exclusions: "", line: "" },
};
const asset: Job = {
  id: "original", batchId: "batch", version: 1, kind: "background", seed: "27", view: "", mode: "real",
  width: 1280, height: 720, prompt: "A coastal village.", latestReviewStatus: "approved", state: "succeeded",
  sequence: 4, attempt: 1, createdAt: 200, error: null, output: {
    width: 1280, height: 720, sha256: "png", graphHash: "graph", modelHash: "model", serverVersion: "local", elapsedMs: 10,
  },
};
const settings = { modelDir: "", comfyPort: 8188, lmPort: 1234 };
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const findButton = (name: string | RegExp) => screen.findByRole("button", { name });

let snapshot: Snapshot;
beforeEach(() => {
  snapshot = { project, paused: false, jobs: [asset] };
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
  vi.spyOn(api, "projects").mockResolvedValue([project]);
  vi.spyOn(api, "snapshot").mockImplementation(async () => snapshot);
  vi.spyOn(api, "references").mockResolvedValue([]);
  vi.spyOn(api, "settings").mockResolvedValue(settings);
  vi.spyOn(api, "diagnose").mockResolvedValue({ settings, ready: true, editReady: true, status: "READY", checks: [] });
  vi.spyOn(api, "image").mockResolvedValue("data:image/png;base64,TEST");
  vi.spyOn(api, "reviews").mockResolvedValue([{ status: "approved", actor: "팀", notes: "채택 기록", createdAt: 120, checklist: [] }]);
  vi.spyOn(api, "rights").mockResolvedValue({ sources: [], blockers: [] });
  vi.spyOn(api, "trash").mockImplementation(async () => {
    snapshot = { ...snapshot, jobs: [{ ...asset, trashedAt: 900 }] };
    return snapshot;
  });
  vi.spyOn(api, "restoreAsset").mockImplementation(async () => {
    snapshot = { ...snapshot, jobs: [asset] };
    return snapshot;
  });
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it("marks mirrored output pixels after rounding, including when comparing overlaid images", async () => {
  vi.spyOn(api, "referenceImage").mockResolvedValue("data:image/png;base64,REFERENCE");
  snapshot.jobs = [{ ...asset, kind: "character", referenceId: "ref", view: rearView, mirrorRear: true,
    rearPatches: [{ x: 111, y: 114, w: 111, h: 200 }, { x: 900, y: 0, w: 100, h: 100 }] }];
  render(<App />);
  fireEvent.click(await findButton(/이미지 검수/));
  click(/시드 27 검수/);
  await screen.findByAltText("후면용 좌우 반전 참조");
  const toggle = screen.getByLabelText("후면 장비 보호 범위 표시");
  expect(screen.queryByLabelText("후면 장비 보호 범위")).toBeNull();
  fireEvent.click(toggle);
  fireEvent.click(screen.getByLabelText("겹쳐 보기"));
  const marks = screen.getByLabelText("후면 장비 보호 범위");
  expect(marks.getAttribute("viewBox")).toBe("0 0 1280 720");
  const boxes = marks.querySelectorAll("rect");
  expect(["x", "y", "width", "height"].map(k => boxes[0].getAttribute(k))).toEqual(["995", "82", "143", "145"]);
  expect(boxes[1].getAttribute("x")).toBe("0");
  fireEvent.click(toggle);
  expect(screen.queryByLabelText("후면 장비 보호 범위")).toBeNull();
});

it("shows the expression edit ellipse at output scale", async () => {
  snapshot.jobs = [{ ...asset, kind: "character", view: expressionViews[0],
    faceMask: { cx: 500, cy: 300, rx: 200, ry: 100 } }];
  render(<App />);
  fireEvent.click(await findButton(/이미지 검수/));
  click(/시드 27 검수/);
  await screen.findByAltText("검수 이미지");
  fireEvent.click(screen.getByLabelText("표정 편집 범위 표시"));
  const mark = screen.getByLabelText("표정 편집 범위").querySelector("ellipse")!;
  expect(["cx", "cy", "rx", "ry"].map(k => mark.getAttribute(k))).toEqual(["640", "216", "256", "72"]);
});

it.each([
  { name: "표정 참조 영역", view: expressionViews[0], options: { portraitCrop: { x: 256, y: 270, size: 320 } } },
  { name: "후면용 좌우 반전 참조", view: rearView, options: { mirrorRear: true } },
])("shows $name in the viewer, overlays it, and switches back to the original", async ({ name, view, options }) => {
  vi.spyOn(api, "referenceImage").mockResolvedValue("data:image/png;base64,REFERENCE");
  snapshot.jobs = [{ ...asset, kind: "character", referenceId: "ref", view, ...options }];
  render(<App />);
  fireEvent.click(await findButton(/이미지 검수/));
  click(/시드 27 검수/);
  const guide = await screen.findByRole("img", { name });
  expect(api.referenceImage).toHaveBeenCalledWith(project.id, "ref");
  if (view === rearView) expect(guide.style.transform).toBe("scaleX(-1)");
  else expect(guide.getAttribute("width")).toBe("320");
  fireEvent.click(screen.getByRole("checkbox", { name: "겹쳐 보기" }));
  expect(guide.style.opacity).toBe("0.5");
  fireEvent.change(screen.getByLabelText("비교할 이미지"), { target: { value: "reference" } });
  const original = screen.getByRole("img", { name: "참조 이미지" });
  expect(original.style.transform).toBe("");
  expect(original.getAttribute("src")).toBe("data:image/png;base64,REFERENCE");
});

it("shows locked details and face limits in review, then clears the guide lines for overlay", async () => {
  vi.spyOn(api, "referenceImage").mockResolvedValue("data:image/png;base64,REFERENCE");
  const context = { drawImage: vi.fn(), beginPath: vi.fn(), ellipse: vi.fn(), stroke: vi.fn() };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(context as unknown as CanvasRenderingContext2D);
  vi.stubGlobal("Image", class {
    onload?: () => void;
    set src(_value: string) { this.onload?.(); }
  });
  snapshot.jobs = [{ ...asset, kind: "character", referenceId: "ref", view: expressionViews[0],
    portraitCrop: { x: 180, y: 50, size: 400 }, faceMask: { cx: 500, cy: 400, rx: 200, ry: 150 },
    locks: { weapon: "crescent staff", weaponSide: "right hand" } }];
  render(<App />);
  fireEvent.click(await findButton(/이미지 검수/));
  click(/시드 27 검수/);
  fireEvent.click(await screen.findByText(/장식·무기·장비 대조/));
  expect(screen.getByText(/오른손/)).toBeTruthy();
  await waitFor(() => expect(context.ellipse).toHaveBeenCalledWith(200, 160, 80, 60, 0, 0, 2 * Math.PI));
  context.ellipse.mockClear();
  context.drawImage.mockClear();
  fireEvent.click(screen.getByRole("checkbox", { name: "겹쳐 보기" }));
  expect(context.drawImage).toHaveBeenCalled();
  expect(context.ellipse).not.toHaveBeenCalled();
});

it("requires confirmation on gallery cards, reports blocked deletion, and preserves the original on error", async () => {
  vi.mocked(api.trash).mockRejectedValue("파생 작업에서 사용 중인 기준본입니다.");
  render(<App />);
  fireEvent.click(await findButton(/이미지 검수/));
  click(/시드 27 삭제/);
  click("취소");
  expect(api.trash).not.toHaveBeenCalled();
  click(/시드 27 삭제/);
  click("휴지통으로 이동");
  expect(await screen.findByRole("alert")).toHaveProperty("textContent", "파생 작업에서 사용 중인 기준본입니다.");
  click("취소");
  expect(screen.getByText("검수 목록 1")).toBeTruthy();
  expect(screen.getByText("휴지통 0")).toBeTruthy();
});

it("deletes from review detail, opens a read-only trash preview, restores and keeps review history", async () => {
  render(<App />);
  fireEvent.click(await findButton(/이미지 검수/));
  click(/시드 27 검수/);
  await screen.findByText("채택 기록");
  click("삭제");
  const confirm = screen.getByRole("button", { name: "휴지통으로 이동" });
  fireEvent.click(confirm); fireEvent.click(confirm);
  await screen.findByText("이미지를 휴지통으로 옮겼습니다.");
  expect(api.trash).toHaveBeenCalledTimes(1);
  expect(api.trash).toHaveBeenCalledWith(project.id, asset.id);
  expect(screen.queryByRole("dialog")).toBeNull();
  click("휴지통 1");
  click(/시드 27 보관 정보/);
  await screen.findByAltText("휴지통 이미지");
  expect(screen.queryByRole("button", { name: "시안 출력" })).toBeNull();
  expect(screen.queryByRole("button", { name: "검수 기록 저장" })).toBeNull();
  expect(api.reviews).toHaveBeenCalledTimes(1);
  click("복원");
  expect(api.restoreAsset).not.toHaveBeenCalled();
  click("이미지 복원");
  await screen.findByText("검수 목록으로 복원했습니다.");
  expect(api.restoreAsset).toHaveBeenCalledWith(project.id, asset.id);
  click("검수 목록 1");
  click(/시드 27 검수/);
  expect(await screen.findByText("채택 기록")).toBeTruthy();
});

it("separates queue trash, previews the stored image and restores it from its row", async () => {
  const removed = { ...asset, id: "removed", seed: "999", trashedAt: 0 };
  snapshot.jobs = [asset, removed];
  vi.mocked(api.restoreAsset).mockImplementation(async () => {
    snapshot = { ...snapshot, jobs: [asset, { ...removed, trashedAt: null }] };
    return snapshot;
  });
  render(<App />);
  fireEvent.click(await findButton(/작업 대기열/));
  expect(screen.getByRole("button", { name: "전체 1", pressed: true })).toBeTruthy();
  expect(screen.queryByText(removed.seed)).toBeNull();
  click("휴지통 1");
  expect(screen.getByText(removed.seed)).toBeTruthy();
  expect(screen.queryByRole("button", { name: "설정 불러오기" })).toBeNull();
  expect(screen.queryByRole("button", { name: "검수" })).toBeNull();
  fireEvent.click(screen.getByTitle("보관 정보 보기"));
  await screen.findByAltText("휴지통 이미지");
  expect(api.image).toHaveBeenCalledWith(project.id, removed.id);
  click("닫기");
  click("복원");
  click("취소");
  expect(api.restoreAsset).not.toHaveBeenCalled();
  click("복원");
  click("이미지 복원");
  await screen.findByRole("button", { name: "휴지통 0", pressed: true });
  expect(api.restoreAsset).toHaveBeenCalledTimes(1);
  expect(api.restoreAsset).toHaveBeenCalledWith(project.id, removed.id);
  expect(screen.queryByText(removed.seed)).toBeNull();
  click("전체 2");
  expect(screen.getByText(removed.seed)).toBeTruthy();
  expect(screen.getAllByRole("button", { name: "검수" })).toHaveLength(2);
});

it("keeps the only job in queue trash when restoration fails", async () => {
  snapshot.jobs = [{ ...asset, trashedAt: 900 }];
  vi.mocked(api.restoreAsset).mockRejectedValue("원본이 변경되어 복원할 수 없습니다.");
  render(<App />);
  fireEvent.click(await findButton(/작업 대기열/));
  click("휴지통 1");
  click("복원");
  click("이미지 복원");
  expect(await screen.findByRole("alert")).toHaveProperty("textContent", "원본이 변경되어 복원할 수 없습니다.");
  click("취소");
  expect(screen.getByRole("button", { name: "휴지통 1", pressed: true })).toBeTruthy();
  expect(screen.getByRole("button", { name: "전체 0" })).toBeTruthy();
  expect(screen.getByText(asset.seed)).toBeTruthy();
});

it("hides trashed results from comparison, queue reuse and delivery, and supports card restoration", async () => {
  const removed = { ...asset, id: "trash", trashedAt: 0, seed: "999" };
  snapshot = { ...snapshot, jobs: [asset, removed] };
  expect(successful(removed)).toBe(false);
  vi.mocked(api.restoreAsset).mockResolvedValue({ ...snapshot, jobs: [asset, { ...removed, trashedAt: null }] });
  render(<App />);
  fireEvent.click(await findButton(/작업 대기열/));
  expect(screen.getAllByRole("button", { name: "설정 불러오기" })).toHaveLength(1);
  click("검수");
  await screen.findByText("채택 기록");
  expect((screen.getByLabelText("비교할 이미지") as HTMLSelectElement).options).toHaveLength(1);
  click("닫기");
  click("게임용 납품");
  expect(screen.getByText("채택본 1개")).toBeTruthy();
  click(/이미지 검수/);
  click("휴지통 1");
  click(/시드 999 복원/);
  click("이미지 복원");
  await screen.findByText("검수 목록 2");
  expect(api.restoreAsset).toHaveBeenCalledWith(project.id, removed.id);
});

it("clears stale delivery selection when an approved asset moves to trash", async () => {
  render(<App />);
  fireEvent.click(await findButton("게임용 납품"));
  click("전체 선택");
  await screen.findByText(/등록된 권리 검토/);
  click("검수·권리 기록");
  await screen.findByText("채택 기록");
  click("삭제"); click("휴지통으로 이동");
  await waitFor(() => expect(screen.getByText("0 / 0 준비 완료")).toBeTruthy());
  expect(screen.queryByText("검수·권리 기록")).toBeNull();
  expect((screen.getByRole("button", { name: "납품 ZIP 만들기" }) as HTMLButtonElement).disabled).toBe(true);
});
