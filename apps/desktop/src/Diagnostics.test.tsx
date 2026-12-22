import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import models from "../../../scripts/models.json";
import { Diagnostics } from "./Diagnostics";
import { deviceAdvice } from "./GpuDiagnostics";
import type { Diagnosis } from "./api";

afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

const report: Diagnosis = {
  settings: { modelDir: "", comfyPort: 8188, lmPort: 1234 },
  ready: true, editReady: true, status: "READY", checks: [], fingerprint: "new",
  hardware: {
    os: "Windows 11", arch: "X64", ramTotal: 32 * 2 ** 30, ramFree: 7 * 2 ** 30,
    nvidiaSmi: false, gpus: [{ index: null, name: "Integrated", driver: null, vramTotal: null, vramFree: null }],
    drives: [{ name: "D", total: 80 * 2 ** 30, free: 10 * 2 ** 30 }],
  },
  server: {
    version: "0.49.0", pytorchVersion: "2.14.1", cudaDevice: 2,
    ramTotal: null, ramFree: null,
    devices: [{ name: "Example GPU", kind: "cuda", index: 0, vramTotal: 16 * 2 ** 30, vramFree: 0 }],
  },
  trials: [{ fingerprint: "old", width: 512, height: 512, edit: false, at: 1, success: true,
    elapsedMs: 2530, detail: "저장 완료" }],
};

it("keeps real trials disabled until the user explicitly repairs invalid settings", () => {
  const run = vi.fn(), test = vi.fn();
  render(<Diagnostics saved={report.settings} diagnosis={{ ...report, status: "SETTINGS_INVALID",
    ready: false, editReady: false, server: null, fingerprint: "" }}
    busy={false} run={run} testGeneration={test} />);
  expect(screen.getByRole("alert").textContent).toContain("기존 설정을 별도로 보관");
  fireEvent.click(screen.getByRole("button", { name: "실제 1장 시험하기" }));
  expect(test).not.toHaveBeenCalled();
  expect(run).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "저장하고 다시 점검" }));
  expect(run).toHaveBeenCalledExactlyOnceWith(report.settings);
});

it("separates local and server devices, unavailable readings and historical trials", () => {
  const test = vi.fn();
  render(<Diagnostics saved={report.settings} diagnosis={report} run={vi.fn()} testGeneration={test} busy={false} />);
  screen.getByText("Integrated");
  screen.getByText("Example GPU");
  screen.getByText(/서버 --cuda-device 2/);
  screen.getByText(/nvidia-smi 탐지 불가/);
  screen.getByText("가용 0 GiB / 전체 16 GiB");
  screen.getByText("가용 10 GiB / 전체 80 GiB");
  screen.getByText(/현재 환경 .*미시험/);
  screen.getByText(/과거 환경 .*512×512 .*성공/);
  expect(test).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "참조 편집" }));
  fireEvent.click(screen.getByRole("button", { name: "768×512" }));
  expect(test).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "실제 1장 시험하기" }));
  expect(test).toHaveBeenCalledExactlyOnceWith({ fingerprint: "new", width: 768, height: 512, edit: true });
});

it("blocks unsupported graph, excessive size, unsaved port and concurrent requests", () => {
  const test = vi.fn();
  const props = { saved: report.settings, diagnosis: { ...report, editReady: false }, busy: false,
    run: vi.fn(), testGeneration: test };
  const { rerender } = render(<Diagnostics {...props} />);
  const submit = () => fireEvent.click(screen.getByRole("button", { name: "실제 1장 시험하기" }));
  fireEvent.click(screen.getByRole("button", { name: "참조 편집" }));
  submit();
  fireEvent.click(screen.getByRole("button", { name: "문구 생성" }));
  for (const label of ["시험 가로(px)", "시험 세로(px)"]) {
    fireEvent.change(screen.getByLabelText(label), { target: { value: "1536" } });
  }
  submit();
  fireEvent.click(screen.getByRole("button", { name: "512×512" }));
  fireEvent.change(screen.getByLabelText(/ComfyUI 포트/), { target: { value: "8199" } });
  submit();
  screen.getByText("설정을 저장하고 다시 점검하세요.");
  rerender(<Diagnostics {...props} trial={{ fingerprint: "new", width: 512, height: 512, edit: false }} />);
  expect((screen.getByRole("button", { name: /시험 중/ }) as HTMLButtonElement).disabled).toBe(true);
  expect(test).not.toHaveBeenCalled();
});

it("keeps trial history and graph support separate by memory mode", () => {
  const settings = { ...report.settings, lowMemory: true };
  const test = vi.fn();
  const current = { ...report, settings, lowMemoryEditReady: false,
    server: { ...report.server!, backend: "cuda", memoryFlags: ["--lowvram"] },
    trials: [{ ...report.trials![0], fingerprint: "new" }] };
  const props = { saved: settings, testGeneration: test, run: vi.fn(), busy: false };
  const { rerender } = render(<Diagnostics {...props} diagnosis={current} />);
  screen.getByText(/서버의 저메모리 옵션 조합/);
  screen.getByText(/현재 환경 .*미시험/);
  screen.getByText(/과거 환경 .*512×512 .*성공/);
  const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
  press("참조 편집");
  press("624×912");
  press("실제 1장 시험하기");
  expect(test).not.toHaveBeenCalled();
  rerender(<Diagnostics {...props} diagnosis={{ ...current, editReady: false, lowMemoryEditReady: true,
    server: { ...current.server, memoryFlags: ["--disable-dynamic-vram", "--lowvram", "--cpu-vae"] } }} />);
  expect(screen.queryByText(/서버의 저메모리 옵션 조합/)).toBeNull();
  press("실제 1장 시험하기");
  expect(test).toHaveBeenCalledExactlyOnceWith({ fingerprint: "new", width: 624, height: 912, edit: true });
});

it.each([["cuda", "저메모리 모드"], ["xpu", "Intel XPU"], ["rocm", "AMD ROCm"],
  ["cpu", "CPU 추론"], ["other", "지원 범위"]])("advises for the actual %s server", (backend, hint) => {
  expect(deviceAdvice({ ...report, server: { ...report.server!, backend,
    devices: [{ ...report.server!.devices[0], vramTotal: 8 * 2 ** 30 }] } })).toContain(hint);
});

it("saves the backend and memory defaults without submitting a trial", () => {
  const run = vi.fn(), test = vi.fn();
  render(<Diagnostics saved={report.settings} diagnosis={report} run={run} testGeneration={test} busy={false} />);
  fireEvent.click(screen.getByLabelText(/이 앱 전용 ComfyUI 서버/));
  fireEvent.change(screen.getByLabelText(/전용 서버 시작 장치/), { target: { value: "xpu" } });
  fireEvent.click(screen.getByLabelText(/저메모리 모드를 기본으로 사용/));
  fireEvent.click(screen.getByRole("button", { name: "실제 1장 시험하기" }));
  fireEvent.click(screen.getByRole("button", { name: "저장하고 다시 점검" }));
  expect(run).toHaveBeenCalledExactlyOnceWith({ ...report.settings, dedicatedComfy: true, lowMemory: true, serverBackend: "xpu" });
  expect(test).not.toHaveBeenCalled();
});

function openHelp(writeText: (url: string) => Promise<void>) {
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  const run = vi.fn();
  render(<Diagnostics saved={{ modelDir: "", comfyPort: 8188, lmPort: 1234 }}
    diagnosis={null} busy={false} run={run} />);
  fireEvent.click(screen.getByText(/필수 모델 직접 받기/));
  return run;
}

it("shows the three model locations and copies only the requested pinned URL", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  const run = openHelp(writeText);
  expect(models).toHaveLength(3);
  for (const model of models) {
    screen.getByText(`models/${model.subdir}/${model.filename}`);
    screen.getByText(model.bytes.toLocaleString("ko-KR") + "바이트");
    screen.getByText(model.sha256);
    expect(model.url).toMatch(/^https:\/\/huggingface\.co\/.+\/resolve\/[a-f0-9]{40}\//);
  }
  expect(screen.queryByRole("link")).toBeNull();
  expect(writeText).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: `${models[1].name} 다운로드 링크 복사` }));
  await screen.findByText("다운로드 링크를 복사했습니다.");
  expect(writeText).toHaveBeenCalledExactlyOnceWith(models[1].url);
  expect(run).not.toHaveBeenCalled();
});

it("offers a selectable URL if the WebView rejects clipboard access", async () => {
  openHelp(vi.fn().mockRejectedValue(new Error("denied")));
  fireEvent.click(screen.getByRole("button", { name: `${models[0].name} 다운로드 링크 복사` }));
  const fallback = await screen.findByDisplayValue(models[0].url) as HTMLInputElement;
  fallback.focus();
  expect(fallback.readOnly).toBe(true);
  expect(fallback.selectionEnd).toBe(models[0].url.length);
});
