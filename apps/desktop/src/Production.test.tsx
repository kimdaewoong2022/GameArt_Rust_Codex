import { afterEach, describe, expect, it, vi } from "vitest";
import { webcrypto } from "node:crypto";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { api, type Decision, type Job, type Project, type Rights, type Snapshot } from "./api";
import { buildBatch, deriveDraft, newDraft, reuseDraft, updateReference } from "./plan";
import { ProjectForm } from "./ProjectForm";
import { ArtDirection } from "./ArtDirection";
import { Queue } from "./Results";
import { RightsPanel } from "./RightsPanel";
import { DeliveryPage, itemFor, issue, maskData, checkMaskPixels, digestForMask, prepareItem } from "./Delivery";
import { Backups } from "./Backups";

const project: Project = {
  id: "demo", name: "등대", version: 2, genre: "RPG", aspect: "16:9",
  style: { palette: "green", lighting: "soft light", detail: "", line: "", exclusions: "logos" },
};
const job: Job = {
  id: "approved", batchId: "batch", kind: "background", version: 1, mode: "real",
  seed: "5", view: "", width: 1280, height: 720, prompt: "Coast. Preserve these locked details (camera = top down).",
  basePrompt: "Coast.", scene: { weather: "fog" }, locks: { camera: "top down" },
  state: "succeeded", error: null, attempt: 1, sequence: 4, createdAt: 4567,
  latestReviewStatus: "approved", output: {
    width: 1280, height: 720, sha256: "a".repeat(64), modelHash: "b".repeat(64),
    graphHash: "c".repeat(64), serverVersion: "test", elapsedMs: 50,
  },
};
const snapshot: Snapshot = { project, paused: false, jobs: [job] };
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const change = (name: string | RegExp, value: string) =>
  fireEvent.change(screen.getByLabelText(name), { target: { value } });

afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe("project and immutable lineage", () => {
  it("copies a prior style into the editor without saving or replacing other project fields", async () => {
    const save = vi.fn();
    vi.spyOn(api, "history").mockResolvedValue([project, {
      ...project, version: 1, name: "earlier", style: { ...project.style, palette: "teal" },
    }]);
    render(<ProjectForm project={project} busy={false} onSave={save} />);
    fireEvent.click(button("스타일 이력"));
    await screen.findByText("v1 · earlier");
    change(/조회 버전/, "1");
    fireEvent.click(button(/편집창에 복사/));
    expect(screen.getByDisplayValue("teal")).toBeTruthy();
    expect(save).not.toHaveBeenCalled();
    fireEvent.click(button("스타일 v3 저장"));
    expect(save).toHaveBeenCalledWith(expect.objectContaining({ name: project.name, style: expect.objectContaining({ palette: "teal" }) }));
  });
  it("pins the approved parent, inherits scene values, and passes a clean base prompt when revising", () => {
    const ref = { id: "ref", name: "coast", parentJobId: job.id, width: job.width, height: job.height, sha256: "a" };
    const next = deriveDraft(job, ref);
    expect(next).toMatchObject({ parentJobId: job.id, referenceId: ref.id, locks: job.locks, prompt: "" });
    expect(updateReference(newDraft(project, "background"), undefined, job, ref)).toMatchObject({
      scene: job.scene, locks: job.locks, parentJobId: job.id, referenceId: ref.id,
    });
    const patch = vi.fn();
    render(<ArtDirection draft={next} parent={job} patch={patch} />);
    expect((screen.getByDisplayValue("top down") as HTMLInputElement).readOnly).toBe(true);
    change("날씨", "rain");
    expect(patch).toHaveBeenCalledWith({ scene: { weather: "rain" } });
    const revised = deriveDraft({ ...job, latestReviewStatus: "revision", referenceId: "ref", parentJobId: "original" });
    expect(buildBatch(revised)).toMatchObject({ revisionOf: job.id, prompt: "Coast.", referenceId: "ref", parentJobId: "original" });
    expect(reuseDraft(job).prompt).toBe(job.basePrompt);
  });
});

describe("queue controls", () => {
  const queue = (jobs: Job[]) => <Queue snapshot={{ ...snapshot, jobs }} open={vi.fn()} reuse={vi.fn()}
    workshop={vi.fn()} move={vi.fn()} busy={false} perform={run => void run()} />;

  it.each([true, false])("asks about remaining compatible work without automatic resume (%s)", apply => {
    vi.spyOn(api, "resolveReduction").mockResolvedValue(snapshot);
    vi.spyOn(api, "pause").mockResolvedValue(snapshot);
    const reductionOffer = { jobId: "trial", width: 624, height: 912, count: 2 };
    render(<Queue snapshot={{ ...snapshot, paused: true, reductionOffer }} open={vi.fn()} reuse={vi.fn()}
      workshop={vi.fn()} move={vi.fn()} busy={false} perform={run => void run()} />);
    screen.getByText(/축소 시험 저장 완료 .*624×912/);
    fireEvent.click(button("대기열 재개"));
    expect(api.resolveReduction).not.toHaveBeenCalled();
    fireEvent.click(button(apply ? "남은 2건에 적용" : "기존 크기 유지"));
    expect(api.resolveReduction).toHaveBeenCalledExactlyOnceWith(project.id, "trial", apply);
    expect(api.pause).not.toHaveBeenCalled();
  });

  it("explains the unavailable real graph and prioritizes an approved reduced job", () => {
    const settings = vi.fn();
    const waiting = { ...job, state: "queued", output: null, attempt: 0 };
    const jobs = [waiting, { ...waiting, id: "trial", referenceId: "r", reducedFrom: "original", seed: "988", createdAt: 5900 }];
    const { container } = render(<Queue snapshot={{ ...snapshot, jobs }} open={vi.fn()} reuse={vi.fn()}
      workshop={vi.fn()} settings={settings} diagnosis={null} move={vi.fn()} busy={false} perform={vi.fn()} />);
    expect(container.querySelector(".job code")?.textContent).toBe("988");
    screen.getByText(/다음 참조 편집 환경/);
    fireEvent.click(button("환경 점검으로 이동"));
    expect(settings).toHaveBeenCalledOnce();
  });

  it("paginates after sorting, jumps to the last page and resets on filter or page size changes", () => {
    const jobs = Array.from({ length: 97 }, (_, i) => ({ ...job, id: String(i), seed: String(1000 + i), createdAt: i }));
    const queued = { ...job, state: "queued", output: null };
    const { container } = render(queue([...jobs, { ...queued, id: "later", seed: "2002", createdAt: 99 },
      { ...queued, id: "first", seed: "2001", createdAt: 98 }]));
    const seeds = () => Array.from(container.querySelectorAll(".job code"), node => node.textContent);
    expect(seeds()).toHaveLength(12);
    expect(seeds().slice(0, 3)).toEqual(["2001", "2002", "1096"]);
    expect(button("이전 페이지")).toHaveProperty("disabled", true);
    fireEvent.click(button("다음 페이지"));
    expect(seeds()[0]).toBe("1086");
    fireEvent.click(button("9페이지"));
    expect(seeds()).toEqual(["1002", "1001", "1000"]);
    expect(button("다음 페이지")).toHaveProperty("disabled", true);
    fireEvent.click(button("이전 페이지"));
    expect(button("8페이지").getAttribute("aria-current")).toBe("page");
    fireEvent.click(button("완료 97"));
    expect(seeds()[0]).toBe("1096");
    fireEvent.click(button("2페이지"));
    change("페이지당 작업 수", "6");
    expect(seeds()).toEqual(["1096", "1095", "1094", "1093", "1092", "1091"]);
    fireEvent.click(button("대기·진행 2"));
    expect(seeds()).toEqual(["2001", "2002"]);
    expect(screen.queryByLabelText("작업 대기열 페이지")).toBeNull();
  });

  it("keeps the current trash page on refresh and falls back when its last result is restored", () => {
    const jobs = Array.from({ length: 13 }, (_, i) => ({
      ...job, id: String(i), seed: String(1000 + i), createdAt: 100 - i, trashedAt: i,
    }));
    const { rerender } = render(queue(jobs));
    fireEvent.click(button("휴지통 13"));
    fireEvent.click(button("다음 페이지"));
    rerender(queue([...jobs]));
    expect(screen.getAllByRole("article")).toHaveLength(1);
    expect(screen.getByText("1000")).toBeTruthy();
    rerender(queue([{ ...jobs[0], trashedAt: null }, ...jobs.slice(1)]));
    expect(screen.getAllByRole("article")).toHaveLength(12);
    expect(screen.queryByText("1000")).toBeNull();
    expect(button("전체 1")).toBeTruthy();
    rerender(queue(jobs));
    expect(button("1페이지").getAttribute("aria-current")).toBe("page");
  });

  it("requests cancellation only for the target active job and shows live step count", async () => {
    vi.spyOn(api, "cancel").mockResolvedValue(snapshot);
    const running = { ...job, state: "running", output: null, progress: { stage: "sampling", done: 2, total: 4 } };
    render(queue([running]));
    expect(screen.getByText("2 / 4")).toBeTruthy();
    fireEvent.click(button("취소 요청"));
    expect(api.cancel).toHaveBeenCalledWith(project.id, job.id);
  });
  it("directs missing originals to local recovery and never offers server reconciliation", () => {
    render(queue([{ ...job, state: "needs_review", error: "OUTPUT_MISSING · 원본 파일을 확인하세요." }]));
    screen.getByText("원본 복구 필요");
    screen.getByText(/originals\/approved\.png/);
    expect(screen.queryByText("제출 여부 수동 판정")).toBeNull();
    expect(screen.queryByText(/ComfyUI 이력에서/)).toBeNull();
  });
  it.each(["GPU_OOM", "RAM_OOM"])("requests explicit reduction on %s without retrying unknown submissions", error => {
    vi.spyOn(api, "resolve").mockResolvedValue(snapshot);
    vi.spyOn(api, "reduce").mockResolvedValue(snapshot);
    vi.spyOn(api, "retry").mockResolvedValue(snapshot);
    const jobs = [{ ...job, id: "uncertain", state: "needs_review", output: null },
      { ...job, id: "OOM", state: "failed", error, output: null }];
    render(queue(jobs));
    fireEvent.click(screen.getByText("제출 여부 수동 판정"));
    change("판정자", "운영"); change("판정 근거", "서버 이력 확인");
    fireEvent.click(button("판정 기록 및 적용"));
    expect(api.resolve).toHaveBeenCalledWith(project.id, "uncertain", "retry_check", "운영", "서버 이력 확인");
    fireEvent.click(screen.getByText("해상도 축소안 검토"));
    expect(api.reduce).not.toHaveBeenCalled();
    fireEvent.click(button("축소 승인 후 새 작업 추가"));
    expect(api.reduce).toHaveBeenCalledWith(project.id, "OOM", 960, 528);
    expect(api.retry).not.toHaveBeenCalled();
  });
});

describe("rights, delivery and backups", () => {
  const report: Rights = { sources: [{ key: "asset:demo", label: "원본", history: [] }], blockers: [] };
  // A two-pixel grayscale PNG with one black and one white pixel.
  const png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAAAAADRSSBWAAAAC0lEQVR4nGNg+A8AAQIBAEK+vGgAAAAASUVORK5CYII=";
  const digest = "ed74d943baff5e8863eafb334ac52a6efac2f3b2881a1ba85bac74f6918dc10a";
  const maskProof = { origin: "자체 제작", evidence: "제작 기록", attribution: "팀" };
  const approved: Decision = {
    ...maskProof, key: "mask:" + digest, actor: "검토자", status: "approved", scope: "delivery", createdAt: 1, expiresAt: null,
  };
  function maskReport(history: Decision[], blockers: string[] = []): Rights {
    return { sources: [{ key: approved.key, label: "마스크", history }], blockers };
  }
  it("matches the digest of the original PNG and uses only an unexpired delivery decision for its exact key", async () => {
    vi.stubGlobal("crypto", webcrypto);
    expect(await digestForMask(png)).toBe(digest);
    const draft = { ...itemFor(job), mask: png, maskDigest: digest, maskRights: maskProof };
    const reports = { [digest]: maskReport([{ ...approved, expiresAt: "2026-12-21" }]) };
    expect(prepareItem(draft, reports, "2026-12-21").maskRights).toEqual(maskProof);
    expect(prepareItem(draft, reports, "2026-12-22").maskRights).toBeUndefined();
    expect(prepareItem(draft, {}).maskRights).toBeUndefined();
    for (const override of [{ status: "revoked" }, { status: "restricted" }, { scope: "internal" }, { key: "another" }] as const) {
      const current = maskReport([{ ...approved, ...override }, approved]);
      expect(prepareItem(draft, { [digest]: current }).maskRights).toBeUndefined();
    }
    expect(prepareItem(draft, { [digest]: maskReport([approved], ["blocked"]) }).maskRights).toBeUndefined();
    expect(prepareItem(draft, reports)).not.toHaveProperty("maskDigest");
  });
  it("applies a project mask decision to all matching items, then blocks delivery on revocation", async () => {
    vi.stubGlobal("crypto", webcrypto);
    vi.stubGlobal("Image", class { async decode() {} });
    // jsdom does not rasterize PNG. Provide the fixture's two decoded pixels.
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
      drawImage: vi.fn(), getImageData: () => ({ data: new Uint8ClampedArray([0, 0, 0, 255, 255, 255, 255, 255]) }),
    } as unknown as CanvasRenderingContext2D);
    vi.spyOn(api, "image").mockResolvedValue("data:image/png;base64," + png);
    vi.spyOn(api, "rights").mockResolvedValue(report);
    vi.spyOn(api, "maskRights").mockResolvedValue(maskReport([], ["마스크 권리 누락"]));
    vi.spyOn(api, "recordMask").mockResolvedValueOnce(maskReport([approved])).mockResolvedValueOnce(
      maskReport([{ ...approved, status: "revoked", createdAt: 2 }, approved], ["마스크 권리 철회"]));
    vi.spyOn(api, "deliver").mockResolvedValue("archive");
    const jobs = [job, { ...job, id: "second", seed: "6" }].map(row => ({ ...row, width: 2, height: 1 }));
    render(<DeliveryPage snapshot={{ ...snapshot, jobs }} revision={0} open={vi.fn()} />);
    fireEvent.click(button("전체 선택"));
    change("묶음 이름", "test"); change("출력 담당자", "담당");
    const upload = async () => {
      const file = new File([Uint8Array.from(atob(png), c => c.charCodeAt(0))], "mask.png", { type: "image/png" });
      fireEvent.change(screen.getByLabelText(/알파 마스크/), { target: { files: [file] } });
      await screen.findByText("마스크 권리 누락");
      fireEvent.click(screen.getByLabelText(/마스크 경계/));
      fireEvent.click(screen.getByLabelText(/구조물, 플레이/));
    };
    await upload();
    expect(api.maskRights).toHaveBeenCalledWith(project.id, digest);
    fireEvent.click(button(/시드 6/));
    await upload();
    expect((button("납품 ZIP 만들기") as HTMLButtonElement).disabled).toBe(true);
    change(/새 판정/, "approved"); change("판정자", approved.actor); change("출처", maskProof.origin);
    change("검토 근거", maskProof.evidence); change(/저작자 표시 문구/, maskProof.attribution);
    fireEvent.click(button("권리 판정 기록"));
    await screen.findByText("2 / 2 준비 완료");
    expect(api.recordMask).toHaveBeenCalledWith(project.id, expect.objectContaining({ key: approved.key, ...maskProof }));
    fireEvent.click(button("납품 ZIP 만들기"));
    await screen.findByText(/archive/);
    const items = vi.mocked(api.deliver).mock.calls[0][1].items;
    expect(items.map(i => i.maskRights)).toEqual([maskProof, maskProof]);
    expect(items[0]).not.toHaveProperty("maskDigest");
    change(/새 판정/, "revoked"); change("판정자", approved.actor); change("검토 근거", "승인 철회");
    fireEvent.click(button("권리 판정 기록"));
    await screen.findByText("마스크 권리 철회");
    expect(screen.getByText("0 / 2 준비 완료")).toBeTruthy();
    expect((button("납품 ZIP 만들기") as HTMLButtonElement).disabled).toBe(true);
  });
  it("records a scoped revocation and shows the updated blockers", async () => {
    vi.spyOn(api, "rights").mockResolvedValue(report);
    vi.spyOn(api, "record").mockResolvedValue({ ...report, blockers: ["원본 · 권리 철회"] });
    render(<RightsPanel projectId={project.id} jobId={job.id} />);
    await screen.findByText(/새 판정/);
    change(/새 판정/, "revoked"); change("출처", "계약"); change("판정자", "담당"); change("검토 근거", "계약 종료");
    change(/만료일/, "2027-01-01");
    fireEvent.click(button("권리 판정 기록"));
    expect(await screen.findByText("원본 · 권리 철회")).toBeTruthy();
    expect(api.record).toHaveBeenCalledWith(project.id, job.id,
      expect.objectContaining({ scope: "delivery", key: "asset:demo", status: "revoked", expiresAt: "2027-01-01" }));
  });
  it("guards cropped and masked deliveries and rejects invalid dimensions and pivots", async () => {
    const item = { ...itemFor(job), framingConfirmed: true };
    expect(issue({ ...item, fit: "crop" })).toContain("자르기");
    expect(issue({ ...item, mask: "data" })).toContain("마스크");
    expect(issue({ ...item, width: 8193 })).toContain("최대");
    expect(issue({ ...item, pivot: [-1, 0] })).toContain("피벗");
    expect(issue({ ...item, name: "com0" })).toContain("예약어");
    await expect(maskData(new File(["bad"], "bad.png"), job)).rejects.toThrow("PNG");
  });
  it("checks both alpha extremes and rejects colored or translucent masks", () => {
    expect(() => checkMaskPixels(new Uint8ClampedArray([0,0,0,255, 120,120,120,255, 255,255,255,255]))).not.toThrow();
    expect(() => checkMaskPixels(new Uint8ClampedArray([0,0,0,255]))).toThrow("흰색");
    expect(() => checkMaskPixels(new Uint8ClampedArray([0,255,0,255]))).toThrow("회색조");
    expect(() => checkMaskPixels(new Uint8ClampedArray([0,0,0,128]))).toThrow("불투명");
  });
  it("includes only approved jobs in the delivery list and enforces the rights gate", async () => {
    vi.spyOn(api, "image").mockResolvedValue("data:image/png;base64,TEST");
    vi.spyOn(api, "rights").mockResolvedValueOnce({ ...report, blockers: ["원본 미검토"] }).mockResolvedValue(report);
    vi.spyOn(api, "deliver").mockResolvedValue("delivery/demo.zip");
    const jobs: Job[] = [job, { ...job, seed: "9", id: "rejected", latestReviewStatus: "rejected" }];
    const props = { snapshot: { ...snapshot, jobs }, open: vi.fn() };
    const { rerender } = render(<DeliveryPage {...props} revision={0} />);
    fireEvent.click(button("전체 선택"));
    await screen.findByText("원본 미검토");
    change("묶음 이름", "coast"); change("출력 담당자", "검토"); change(/형식/, "webp");
    fireEvent.click(screen.getByLabelText(/구조물, 플레이/));
    expect((button("납품 ZIP 만들기") as HTMLButtonElement).disabled).toBe(true);
    rerender(<DeliveryPage {...props} revision={1} />);
    await waitFor(() => expect((button("납품 ZIP 만들기") as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(button("납품 ZIP 만들기"));
    await screen.findByText(/delivery\/demo.zip/);
    expect(api.deliver).toHaveBeenCalledWith(project.id, {
      name: "coast", actor: "검토", items: [expect.objectContaining({ jobId: job.id, format: "webp", framingConfirmed: true })],
    });
  });
  it("targets the selected backup when restoring a separate project", async () => {
    const restore = vi.fn();
    vi.spyOn(api, "backups").mockResolvedValue([]);
    vi.spyOn(api, "backup").mockResolvedValue({ id: "copy-1", name: project.name, createdAt: 123, files: 10 });
    vi.spyOn(api, "restore").mockResolvedValue({ ...project, id: "other" });
    render(<Backups snapshot={snapshot} restored={restore} />);
    await screen.findByText("저장된 백업이 없습니다.");
    expect(screen.getByText(/이전 대기 작업을 취소/)).toBeTruthy();
    expect(screen.getByText(/기존 납품물은 증빙 폴더/)).toBeTruthy();
    expect(screen.getByText(/권리 검토와 승인이 필요/)).toBeTruthy();
    fireEvent.click(button("현재 프로젝트 백업"));
    fireEvent.click(await screen.findByRole("button", { name: "새 프로젝트로 복원" }));
    await waitFor(() => expect(restore).toHaveBeenCalledWith(expect.objectContaining({ id: "other" })));
    expect(api.restore).toHaveBeenCalledWith("copy-1");
  });
});
