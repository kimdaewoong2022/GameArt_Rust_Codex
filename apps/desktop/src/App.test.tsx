import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { api, type Batch, type Job, type Project, type Snapshot, type Trend } from "./api";
import { buildBatch, newDraft, reuseDraft, stylePrompt, successful, variants } from "./plan";
import { recent, sourceText } from "./Planner";
import App from "./App";

const project: Project = {
  id: "project-1", name: "등대", version: 2, genre: "RPG", aspect: "16:9",
  style: { palette: "green", lighting: "soft light", detail: "", line: "", exclusions: "logos" },
};
const job: Job = {
  id: "job-1", batchId: "batch-1", kind: "character", version: 1, mode: "simulation",
  seed: "9007199254740993", view: variants.character[1][1],
  width: 832, height: 1216, prompt: "A keeper. " + variants.character[1][1],
  state: "simulated", error: null, attempt: 1, sequence: 4, createdAt: 4567, output: null,
};
const snapshot: Snapshot = { project, paused: false, jobs: [job] };
const settings = { modelDir: "", comfyPort: 8188, lmPort: 1234 };
const trend: Trend = {
  id: "source-1", summary: "종이", url: "https://example.org/", features: "paper grain",
  usage: "texture", evidence: "notes", publishedAt: "2026-04-14", collectedAt: 2,
};

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe("batch construction", () => {
  const draft = { ...newDraft(project), seed: job.seed, count: 2, prompt: "a keeper" };
  it("passes full 64-bit sequences as decimal strings and omits UI-only history", () => {
    const batch = buildBatch({ ...draft, sourcePrompt: "previous" });
    expect(batch).toMatchObject({ seeds: [job.seed, "9007199254740994"] });
    expect(batch).not.toHaveProperty("sourcePrompt");
    expect(buildBatch({ ...draft, seed: "18446744073709551614" })).toMatchObject({
      seeds: ["18446744073709551614", "18446744073709551615"],
    });
  });
  it("rejects overflow, malformed seeds, bad sizes, oversized combinations and prompts", () => {
    for (const invalid of [
      { seed: "18446744073709551615" }, { seed: "-1" }, { seed: "012" }, { seed: "1.2" }, { width: 513 },
      { width: 1536, height: 1536 }, { count: 51, views: ["", "day"] }, { prompt: "a".repeat(4000), views: ["day"] },
    ]) expect(typeof buildBatch({ ...draft, ...invalid })).toBe("string");
  });
  it("restores an earlier version, seed and view without duplicating suffixes", () => {
    const draft = reuseDraft({ ...job, trendIds: [trend.id], referenceId: "ref" });
    expect(draft).toMatchObject({
      views: [job.view], prompt: "A keeper.", version: 1, referenceId: "ref", trendIds: [trend.id], seed: job.seed,
    });
    expect(draft.batchId).not.toBe(job.batchId);
    expect(successful(job)).toBe(false);
    expect(stylePrompt(project.style)).toBe("Color palette: green. Lighting: soft light. Avoid: logos");
  });
  it("never substitutes collection dates for unknown publication dates", () => {
    const date = Date.parse("2026-05-01");
    expect(recent(trend, date)).toBe(true);
    expect(recent({ ...trend, collectedAt: date, publishedAt: null }, date)).toBe(false);
    expect(recent({ ...trend, publishedAt: "2025-05-01" }, date)).toBe(false);
    const restored = { ...draft, trendIds: [trend.id], prompt: "a paper grain study\npaper grain\nsoft light" };
    expect(sourceText(restored, [trend])).toBe("a paper grain study\nsoft light");
  });
});

function preview(_: string, batch: Batch) {
  return Promise.resolve(batch.views.flatMap((view, i) => batch.seeds.map((seed, j) => {
    const index = i * batch.seeds.length + j;
    return { index, seed, view, prompt: batch.prompt + " " + view, selected: !batch.excluded.includes(index) };
  })));
}

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const change = (label: string | RegExp, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
const openStudio = async () => {
  render(<App />);
  await screen.findByRole("heading", { name: "작업실" });
};

describe("desktop workflow with a test IPC adapter", () => {
  beforeEach(() => {
    vi.stubGlobal("__TAURI_INTERNALS__", {});
    vi.stubGlobal("localStorage", { getItem: () => null, setItem: vi.fn() });
    vi.spyOn(api, "projects").mockResolvedValue([project]);
    vi.spyOn(api, "snapshot").mockResolvedValue(snapshot);
    vi.spyOn(api, "references").mockResolvedValue([]);
    vi.spyOn(api, "settings").mockResolvedValue(settings);
    vi.spyOn(api, "diagnose").mockResolvedValue({ settings, ready: false, editReady: false, status: "MODEL_ONLY", checks: [] });
    vi.spyOn(api, "preview").mockImplementation(preview);
    vi.spyOn(api, "enqueue").mockResolvedValue(snapshot);
    vi.spyOn(api, "trends").mockResolvedValue([trend]);
  });
  it("creates a project from a clean launch and saves a separate style revision", async () => {
    vi.mocked(api.projects).mockResolvedValue([]);
    vi.spyOn(api, "create").mockResolvedValue(project);
    vi.spyOn(api, "save").mockResolvedValue({ ...project, version: 3 });
    render(<App />);
    await screen.findByRole("heading", { name: "새 프로젝트" });
    change(/프로젝트 이름/, "등대");
    fireEvent.click(button(/프로젝트 만들기/));
    await screen.findByRole("heading", { name: "작업실" });
    expect(api.create).toHaveBeenCalledWith(expect.objectContaining({ name: "등대" }));
    fireEvent.click(button("프로젝트 설정"));
    change("색상 팔레트", "blue");
    fireEvent.click(button("스타일 v3 저장"));
    await screen.findByText("스타일 v3");
    expect(api.save).toHaveBeenCalledWith(project.id, expect.objectContaining({ style: expect.objectContaining({ palette: "blue" }) }));
  });
  it("previews six combinations, excludes a row and guards against duplicate clicks", async () => {
    await openStudio();
    fireEvent.click(button("예시 입력"));
    fireEvent.click(button("3면도 선택"));
    change("시드 수", "2");
    await screen.findByText("6 / 6건");
    fireEvent.click(screen.getAllByRole("checkbox")[2]);
    const submit = await screen.findByRole("button", { name: "5건 시뮬레이션 시작" });
    fireEvent.click(submit);
    fireEvent.click(submit);
    await screen.findByRole("heading", { name: "작업 대기열" });
    expect(api.enqueue).toHaveBeenCalledTimes(1);
    expect(api.enqueue).toHaveBeenCalledWith(project.id, expect.objectContaining({ excluded: [1], mode: "simulation" }));
    expect(screen.getByText("시험 완료")).toBeTruthy();
  });
  it("blocks real generation when components are missing", async () => {
    await openStudio();
    fireEvent.click(button("예시 입력"));
    fireEvent.click(button("실제 생성"));
    const submit = await screen.findByRole("button", { name: "1건 생성 요청" });
    expect((submit as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(submit);
    expect(api.enqueue).not.toHaveBeenCalled();
  });
  it("removes unchecked trend text and keeps manual prompts when LM Studio fails", async () => {
    vi.spyOn(api, "models").mockRejectedValue("LM Studio 연결 실패");
    await openStudio();
    change(/프롬프트 영문/, "lantern");
    fireEvent.click(button(/기획·트렌드/));
    fireEvent.click(await screen.findByRole("button", { name: "전체 1" }));
    fireEvent.click(screen.getByLabelText("종이"));
    fireEvent.click(button("모델 조회"));
    await screen.findByText("LM Studio 연결 실패");
    fireEvent.click(button("자료 선택 적용"));
    expect(screen.getByDisplayValue("lantern paper grain")).toBeTruthy();
    fireEvent.click(button(/기획·트렌드/));
    fireEvent.click(await screen.findByLabelText("종이"));
    fireEvent.click(button("자료 선택 적용"));
    await waitFor(() => expect(screen.getByDisplayValue("lantern")).toBeTruthy());
  });
  it("prevents applying a plan that conflicts with locked attributes", async () => {
    vi.spyOn(api, "models").mockResolvedValue(["local"]);
    vi.spyOn(api, "plan").mockResolvedValue({ summaryKo: "변경", promptEn: "blue", trendIds: [], conflicts: ["외투"] });
    await openStudio();
    fireEvent.click(button(/기획·트렌드/));
    fireEvent.click(button("모델 조회"));
    await screen.findByText("local");
    change("장면 설명", "등대지기");
    fireEvent.click(button(/모델로 영문/));
    await screen.findByText("충돌 · 외투");
    expect((button("제안 적용") as HTMLButtonElement).disabled).toBe(true);
  });

  it("exposes cancel and retry only on the correct jobs and never on ambiguous responses", async () => {
    const jobs = ["queued", "failed", "needs_review"].map(state => ({ ...job, mode: "real" as const, state, id: state }));
    const queue = { ...snapshot, jobs };
    vi.mocked(api.snapshot).mockResolvedValue(queue);
    vi.spyOn(api, "cancel").mockResolvedValue(queue);
    vi.spyOn(api, "retry").mockResolvedValue(queue);
    vi.spyOn(api, "pause").mockResolvedValue({ ...queue, paused: true });
    await openStudio();
    fireEvent.click(button(/작업 대기열/));
    expect(screen.getByText(/자동 재전송하지 않습니다/)).toBeTruthy();
    fireEvent.click(button("취소"));
    await waitFor(() => expect(api.cancel).toHaveBeenCalledWith(project.id, "queued"));
    fireEvent.click(button("재시도"));
    await waitFor(() => expect(api.retry).toHaveBeenCalledWith(project.id, "failed"));
    fireEvent.click(button(/다음 작업부터/));
    await screen.findByRole("button", { name: "대기열 재개" });
    expect(api.pause).toHaveBeenCalledWith(project.id, true);
  });

  it("filters automatic checks to unreviewed live results needing manual inspection", async () => {
    const flagged: Job = { ...job, mode: "real", state: "succeeded", quality: "수동 검수 필요 · 장비",
      output: { width: 832, height: 1216, sha256: "a", modelHash: "b", graphHash: "c", serverVersion: "test", elapsedMs: 50 } };
    vi.mocked(api.snapshot).mockResolvedValue({ ...snapshot, jobs: [
      flagged, { ...flagged, id: "passed", quality: "기초 검사 통과" },
      { ...flagged, id: "reviewed", latestReviewStatus: "approved" },
      { ...flagged, id: "removed", trashedAt: 1 },
      { ...flagged, id: "retry", quality: "재생성 등록 · 장비" },
    ] });
    await openStudio();
    fireEvent.click(button(/작업 대기열/));
    fireEvent.click(button("확인 필요 1"));
    expect(screen.getByText("자동 검사 · 수동 검수 필요 · 장비")).toBeTruthy();
    expect(button("검수")).toBeTruthy();
    expect(screen.queryByText(/기초 검사 통과/)).toBeNull();
  });

  it("keeps queued checks pending and filters automatic review candidates separately from trash", async () => {
    const result: Job = { ...job, mode: "real", state: "succeeded", quality: "기초 검사 통과",
      output: { width: 832, height: 1216, sha256: "a", modelHash: "b", graphHash: "c", serverVersion: "test", elapsedMs: 50 } };
    vi.spyOn(api, "image").mockResolvedValue("data:image/png;base64,TEST");
    vi.mocked(api.snapshot).mockResolvedValue({ ...snapshot, jobs: [
      result, { ...result, id: "approved", latestReviewStatus: "approved" },
      { ...result, id: "pending", quality: "검사 대기" },
      { ...result, id: "original", quality: "재생성 등록 · 방패" },
      { ...result, id: "again", retryOf: "original", quality: "수동 검수 필요 · 방패" },
      { ...result, id: "removed", trashedAt: 1, quality: "검사 대기" },
    ] });
    await openStudio();
    fireEvent.click(button(/작업 대기열/));
    expect(button("완료 4")).toBeTruthy();
    fireEvent.click(button("대기·진행 1"));
    expect(screen.getByText("자동 검사 대기")).toBeTruthy();
    fireEvent.click(button(/이미지 검수/));
    fireEvent.click(button("기초 검사 통과 · 미검수 1"));
    expect(screen.getAllByText("기초 검사 통과")).toHaveLength(1);
    expect(screen.queryByText("채택")).toBeNull();
    fireEvent.click(button("수동 검수 필요 1"));
    expect(screen.getByText("재생성 · 수동 검수 필요 · 방패")).toBeTruthy();
    fireEvent.click(button("자동 재생성 1"));
    expect(screen.queryByText("재생성 등록 · 방패")).toBeNull();
    fireEvent.click(button("휴지통 1"));
    expect(screen.queryByRole("group", { name: "자동 검사 결과 필터" })).toBeNull();
    expect(screen.getByText("검사 대기")).toBeTruthy();
  });

  it("groups by reference, version and exact starting seed without hiding orphan originals", async () => {
    const result: Job = { ...job, referenceId: "hero", mode: "real", state: "succeeded", quality: "기초 검사 통과",
      output: { width: 832, height: 1216, sha256: "a", modelHash: "b", graphHash: "c", serverVersion: "test", elapsedMs: 50 } };
    vi.spyOn(api, "image").mockResolvedValue("data:image/png;base64,TEST");
    vi.spyOn(api, "referenceImage").mockResolvedValue("data:image/png;base64,REF");
    vi.mocked(api.references).mockResolvedValue([{ id: "hero", name: "기사", width: 832, height: 1216, sha256: "abc" }]);
    const side = { ...result, view: variants.character[2][1] };
    vi.mocked(api.snapshot).mockResolvedValue({ ...snapshot, jobs: [
      { ...side, id: "retry", retryOf: "side", seed: "9007199254740995", quality: "수동 검수 필요 · 손" },
      { ...side, id: "side", quality: "재생성 등록 · 손" }, result,
      { ...result, id: "gone", trashedAt: 1, retryOf: result.id },
      { ...result, id: "next", seed: "9007199254740992" },
      { ...result, id: "earlier", version: 2 },
      { ...result, id: "other", referenceId: "knight" },
    ] });
    await openStudio();
    fireEvent.click(button(/이미지 검수/));
    const picker = await screen.findByLabelText("기준본과 시작 시드") as HTMLSelectElement;
    expect(picker.options).toHaveLength(5);
    const option = await screen.findByRole("option", { name: /기사.*v1.*9007199254740993.*3장/ }) as HTMLOptionElement;
    fireEvent.change(picker, { target: { value: option.value } });
    expect(await screen.findByAltText("검수 기준본")).toBeTruthy();
    expect(button("전체 3")).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: /재생성 전 원본 숨기기/ }));
    expect(button("전체 2")).toBeTruthy();
    const tiles = screen.getAllByRole("button", { name: /시드 .* 검수$/ });
    expect(tiles.map(t => t.getAttribute("aria-label"))).toEqual([expect.stringContaining("정면"), expect.stringContaining("9007199254740995")]);
    fireEvent.click(button("수동 검수 필요 1"));
    expect(screen.getAllByRole("button", { name: /시드 .* 검수$/ })).toHaveLength(1);
    fireEvent.click(button("휴지통 1"));
    expect(screen.queryByLabelText("기준본과 시작 시드")).toBeNull();
  });

  it("requires review before creating a proof and rechecks rights in the export request", async () => {
    const output = {
      width: 832, height: 1216, sha256: "a".repeat(64), modelHash: "b".repeat(64),
      graphHash: "c".repeat(64), serverVersion: "test", elapsedMs: 50,
    };
    vi.mocked(api.snapshot).mockResolvedValue({ ...snapshot, jobs: [{ ...job, mode: "real", state: "succeeded", output }] });
    vi.spyOn(api, "image").mockResolvedValue("data:image/png;base64,TEST");
    vi.spyOn(api, "reviews").mockResolvedValue([]);
    vi.spyOn(api, "review").mockImplementation(async (_, __, input) => [{ ...input, createdAt: 100 }]);
    vi.spyOn(api, "export").mockResolvedValue("proof/preview");
    await openStudio();
    fireEvent.click(button(/작업 대기열/));
    fireEvent.click(button("검수"));
    await screen.findByText("미검수");
    fireEvent.click(button("시안 출력"));
    expect(screen.getByText("채택된 이미지만 출력할 수 있습니다.")).toBeTruthy();
    fireEvent.click(button("검수"));
    change("검수자", "검수 담당");
    expect((button("검수 기록 저장") as HTMLButtonElement).disabled).toBe(true);
    for (const field of ["얼굴형·머리", "의상·색상", "비율·포즈", "장비 좌우", "잘림·여백", "문자·로고"]) {
      fireEvent.click(screen.getByLabelText(field));
    }
    fireEvent.click(button("검수 기록 저장"));
    await screen.findByText("검수 이력을 저장했습니다.");
    fireEvent.click(button("시안 출력"));
    expect((button("내부 시안 출력") as HTMLButtonElement).disabled).toBe(true);
    change("검토자", "권리 담당");
    for (const field of screen.getAllByPlaceholderText("검토 근거를 입력하세요")) {
      fireEvent.change(field, { target: { value: "검토 기록" } });
    }
    fireEvent.click(screen.getByLabelText("내부 사용 권리를 확인했습니다."));
    fireEvent.click(button("내부 시안 출력"));
    await screen.findByText(/proof\/preview/);
    expect(api.export).toHaveBeenCalledWith(project.id, job.id, expect.objectContaining({
      actor: "권리 담당", rightsConfirmed: true, evidence: expect.stringContaining("검토 기록"),
    }));
  });
});
