import { useState } from "react";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api, type Project, type PromptIdea } from "../api";
import { newDraft, type Draft } from "../plan";
import { PromptEditor } from "./PromptEditor";

const project: Project = {
  id: "studio", version: 3, name: "궤도", genre: "SF", aspect: "16:9",
  style: { palette: "", lighting: "", detail: "", exclusions: "", line: "" },
};
const genre = "시간 여행 수사극";
const brief = "시계 속에서 단서를 찾는다.";
const gpu = "gameart-gpu-qwen3-4b";
const shared = {
  genre: { label: "시간 추리", text: "a time travel mystery game" },
  style: { label: "동판화", text: "Fine etched lines define the forms." },
  lighting: { label: "기름등", text: "A low oil lamp lights the scene." },
  palette: { label: "은과 녹청", text: "Use silver and verdigris." },
};
const characters: PromptIdea[] = [
  { title: "사라진 분침", fields: { ...shared, gear: { label: "분침 검", text: "A sword resembles a minute hand." } } },
  { title: "정지한 추", fields: { ...shared, gear: { label: "진자", text: "A pendulum hangs from a chain." } } },
];
const button = (name: string | RegExp) => screen.getByRole("button", { name });
const click = (name: string | RegExp) => fireEvent.click(button(name));
const change = (name: string, value: string) => fireEvent.change(screen.getByLabelText(name), { target: { value } });

function open(values: Partial<Draft> = {}) {
  const apply = vi.fn<(patch: Partial<Draft>) => void>();
  function Editor() {
    const [draft, setDraft] = useState<Draft>(() => ({ ...newDraft(project, values.kind), ...values }));
    return <PromptEditor projectId={project.id} draft={draft} genre={project.genre}
      apply={patch => { apply(patch); setDraft({ ...draft, ...patch }); }} />;
  }
  render(<Editor />);
  click("자동 편집기");
  return apply;
}

beforeEach(() => {
  vi.spyOn(api, "models").mockResolvedValue(["local", "gameart-planner"]);
  vi.spyOn(api, "ideas").mockResolvedValue(characters);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("shows the first pair of four while busy and lets the user apply it after the next batch fails", async () => {
  let fail!: (error: string) => void;
  vi.mocked(api.ideas).mockImplementationOnce((_project, _request, onBatch) => {
    onBatch?.(characters);
    return new Promise<PromptIdea[]>((_, reject) => { fail = reject; });
  });
  const apply = open();
  click("로컬 LLM");
  await screen.findByDisplayValue("gameart-planner");
  const controls = within(screen.getByRole("group", { name: "후보 수" }));
  controls.getByRole("button", { name: "2개", pressed: true });
  fireEvent.click(controls.getByRole("button", { name: "4개" }));
  controls.getByRole("button", { name: "4개", pressed: true });
  const request = button("캐릭터 후보 4개 받기");
  fireEvent.click(request);
  expect(vi.mocked(api.ideas).mock.calls[0][1].count).toBe(4);
  expect(request).toHaveProperty("disabled", true);
  for (const choice of controls.getAllByRole("button")) expect(choice).toHaveProperty("disabled", true);
  expect(screen.getByLabelText("후보 수 직접 선택")).toHaveProperty("disabled", true);
  screen.getByText("사라진 분침");
  screen.getByText("정지한 추");
  await act(async () => { fail("후속 생성 오류"); });
  expect(screen.getByRole("alert").textContent).toContain("후속 생성 오류");
  expect(button("새 후보 4개 더 받기")).toHaveProperty("disabled", false);
  click(/사라진 분침/);
  click("프롬프트 적용");
  expect(apply.mock.calls[0][0].prompt).toContain("A sword resembles a minute hand.");
});

it("merges streamed and final results once, accepts odd counts and avoids eight distinct recent titles", async () => {
  const places = Array.from({ length: 9 }, (_, i) => ({
    title: "관측소 " + (i + 1), fields: { ...shared, place: { label: "별탑", text: "An observatory" } },
  }));
  const first = places.slice(0, 6);
  const next = places.slice(6);
  vi.mocked(api.ideas).mockImplementationOnce(async (_project, _request, onBatch) => {
    for (let i = 0; i < first.length; i += 2) onBatch?.(first.slice(i, i + 2));
    return first;
  }).mockResolvedValueOnce(next).mockRejectedValueOnce("생성 중단");
  open({ kind: "background" });
  click("로컬 LLM");
  await screen.findByDisplayValue("gameart-planner");
  const select = screen.getByLabelText("후보 수 직접 선택") as HTMLSelectElement;
  expect(Array.from(select.options, option => option.value)).toEqual(Array.from({ length: 12 }, (_, i) => String(i + 1)));
  click("6개");
  click("배경 후보 6개 받기");
  await screen.findByRole("button", { name: "새 후보 6개 더 받기" });
  expect(vi.mocked(api.ideas).mock.calls[0][1]).toMatchObject({ kind: "background", count: 6, avoid: [] });
  expect(screen.getAllByText(/^관측소 \d+$/).map(el => el.textContent).sort()).toEqual(first.map(p => p.title));
  change("후보 수 직접 선택", "3");
  click("새 후보 3개 더 받기");
  await screen.findByText("관측소 9");
  expect(vi.mocked(api.ideas).mock.calls[1][1]).toMatchObject({
    count: 3, avoid: first.map(p => p.title),
  });
  click("8개");
  click("새 후보 8개 더 받기");
  await screen.findByRole("alert");
  const { count, avoid } = vi.mocked(api.ideas).mock.calls[2][1];
  expect(count).toBe(8);
  expect(avoid).toHaveLength(8);
  expect(new Set(avoid).size).toBe(8);
  expect(avoid).toEqual(expect.arrayContaining(next.map(p => p.title)));
  expect(places.map(p => p.title)).toEqual(expect.arrayContaining(avoid));
});

it("prefers the GPU planner, keeps cache clearing opt-in and reports elapsed seconds after a retry", async () => {
  vi.mocked(api.models).mockResolvedValue(["local", "gameart-planner", gpu]);
  vi.mocked(api.ideas).mockRejectedValueOnce("GPU 메모리 부족");
  open();
  click("로컬 LLM");
  await screen.findByDisplayValue("Qwen3 4B · GPU 가속");
  expect(api.models).toHaveBeenCalledExactlyOnceWith(true);
  const consent = screen.getByRole("checkbox", { name: /유휴 ComfyUI 모델 캐시/ });
  expect(consent).toHaveProperty("checked", false);
  click("캐릭터 후보 2개 받기");
  expect(consent).toHaveProperty("disabled", true);
  expect(screen.getByRole("status").textContent).not.toContain("1분");
  expect((await screen.findByRole("alert")).textContent).toContain("GPU 메모리 부족");
  const first = vi.mocked(api.ideas).mock.calls[0][1];
  expect(first.modelId).toBe(gpu);
  expect(first).not.toHaveProperty("clearIdleCache");
  fireEvent.click(consent);
  click("캐릭터 후보 2개 받기");
  await screen.findByText(/^생성 시간 \d+\.\d초$/);
  expect(api.ideas).toHaveBeenLastCalledWith(project.id, { ...first, clearIdleCache: true }, expect.any(Function));
  expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps an explicit regular model on refresh and never sends GPU consent with its request", async () => {
  vi.mocked(api.models).mockResolvedValue(["gameart-planner", gpu]);
  open();
  click("로컬 LLM");
  await screen.findByDisplayValue("Qwen3 4B · GPU 가속");
  fireEvent.click(screen.getByRole("checkbox", { name: /유휴 ComfyUI 모델 캐시/ }));
  change("로컬 기획 모델", "gameart-planner");
  expect(screen.queryByRole("checkbox", { name: /유휴 ComfyUI 모델 캐시/ })).toBeNull();
  click("모델 새로고침");
  await screen.findByDisplayValue("gameart-planner");
  click("캐릭터 후보 2개 받기");
  expect(screen.getByRole("status").textContent).toContain("1분");
  await screen.findByText("사라진 분침");
  const request = vi.mocked(api.ideas).mock.calls[0][1];
  expect(request.modelId).toBe("gameart-planner");
  expect(request).not.toHaveProperty("clearIdleCache");
});

it("only queries models on demand and keeps direct editing available during an outage", async () => {
  vi.mocked(api.models).mockRejectedValueOnce("offline").mockResolvedValueOnce([]);
  open();
  expect(api.models).not.toHaveBeenCalled();
  click("로컬 LLM");
  expect((await screen.findByRole("alert")).textContent).toContain("연결할 수 없습니다");
  expect(button("캐릭터 후보 2개 받기")).toHaveProperty("disabled", true);
  expect(button("프롬프트 적용")).toHaveProperty("disabled", true);
  click("직접 조합");
  expect(button("프롬프트 적용")).toHaveProperty("disabled", false);
  click("로컬 LLM");
  click("모델 새로고침");
  await screen.findByText(/사용할 모델이 없습니다/);
  click("모델 새로고침");
  await screen.findByDisplayValue("gameart-planner");
  expect(button("캐릭터 후보 2개 받기")).toHaveProperty("disabled", false);
  expect(api.models).toHaveBeenCalledTimes(3);
  expect(api.ideas).not.toHaveBeenCalled();
});

it("requests a custom genre with fixed details, previews either candidate and restores the applied settings", async () => {
  const apply = open({ prompt: "Private draft.", locks: { hair: "white hair" } });
  click("역할 조합 고정");
  change("마력", "2");
  click("로컬 LLM");
  await screen.findByDisplayValue("gameart-planner");
  change("로컬 기획 모델", "local");
  change("원하는 게임 장르", " ");
  expect(button("캐릭터 후보 2개 받기")).toHaveProperty("disabled", true);
  change("원하는 게임 장르", genre);
  change("세계관과 캐릭터 아이디어", brief);
  click("캐릭터 후보 2개 받기");
  await screen.findByText("사라진 분침");
  expect(api.ideas).toHaveBeenCalledExactlyOnceWith(project.id, {
    modelId: "local", kind: "character", version: 3, count: 2, genre, brief, avoid: [],
    fixed: { role: "An orbital rescue specialist", appearance: "", "locks.hair": "white hair",
      "stat.magic": "Small sparks circle each wrist in a tight spiral." },
  }, expect.any(Function));
  expect(button("프롬프트 적용")).toHaveProperty("disabled", true);
  click(/사라진 분침/);
  screen.getByText(/A sword resembles/);
  click(/정지한 추/);
  expect(screen.queryByText(/A sword resembles/)).toBeNull();
  const preview = screen.getByText(/A pendulum hangs/).closest("p")?.textContent;
  expect(preview).toContain("An orbital rescue specialist in a time travel mystery game.");
  expect(preview).toContain("Small sparks circle");
  expect(preview).toContain("Use silver and verdigris.");
  expect(apply).not.toHaveBeenCalled();
  click("직접 조합");
  expect(button("은과 녹청").getAttribute("aria-pressed")).toBe("true");
  expect(button("색상 지정 안 함").getAttribute("aria-pressed")).toBe("false");
  click("색상 지정 안 함");
  expect(screen.queryByText(/Use silver and verdigris/)).toBeNull();
  click("은과 녹청");
  click("로컬 LLM");
  expect(button(/정지한 추/).getAttribute("aria-pressed")).toBe("true");
  click("프롬프트 적용");
  expect(apply.mock.calls[0][0].prompt).toBe(preview);
  click("자동 편집기");
  expect(button("역할 조합 고정").getAttribute("aria-pressed")).toBe("true");
  screen.getByDisplayValue(/진자/);
  click("로컬 LLM");
  await screen.findByDisplayValue("local");
  screen.getByDisplayValue(genre);
  screen.getByDisplayValue(brief);
  click("프롬프트 적용");
  expect(apply.mock.calls[1][0].prompt).toBe(preview);
});

it("avoids both previous titles and retains the selected background after a failed retry", async () => {
  vi.mocked(api.ideas).mockResolvedValueOnce([
    { title: "빗방울 시계", fields: { ...shared, place: { label: "온실", text: "A glass conservatory" } } },
    { title: "녹슨 증기", fields: { ...shared, place: { label: "역", text: "A station in the mist" } } },
  ]).mockRejectedValueOnce("모델 응답 오류");
  const apply = open({ kind: "background" });
  click("로컬 LLM");
  await screen.findByDisplayValue("gameart-planner");
  click("배경 후보 2개 받기");
  await screen.findByText("빗방울 시계");
  click(/빗방울 시계/);
  const preview = screen.getByText(/A glass conservatory/).closest("p")?.textContent;
  click("새 후보 2개 더 받기");
  expect((await screen.findByRole("alert")).textContent).toContain("모델 응답 오류");
  expect(api.ideas).toHaveBeenLastCalledWith(project.id, expect.objectContaining({
    kind: "background", count: 2, avoid: ["빗방울 시계", "녹슨 증기"],
  }), expect.any(Function));
  expect(button(/빗방울 시계/).getAttribute("aria-pressed")).toBe("true");
  click("프롬프트 적용");
  expect(apply.mock.calls[0][0].prompt).toBe(preview);
});

it("starts with the manually chosen genre and keeps pinned model details across new rounds", async () => {
  vi.mocked(api.ideas).mockResolvedValueOnce(characters).mockResolvedValueOnce([
    { title: "산호 파수꾼", fields: { ...shared, role: { label: "파수꾼", text: "A coral guardian" } } },
    { title: "해류 추적자", fields: { ...shared, role: { label: "추적자", text: "A current tracker" } } },
  ]);
  open();
  change("게임 장르", "6");
  click("로컬 LLM");
  await screen.findByDisplayValue("gameart-planner");
  expect(screen.getByLabelText("원하는 게임 장르")).toHaveProperty("value", "해양 어드벤처");
  click("캐릭터 후보 2개 받기");
  await screen.findByText("사라진 분침");
  click(/사라진 분침/);
  click("직접 조합");
  click("장비 조합 고정");
  click("로컬 LLM");
  click("새 후보 2개 더 받기");
  await screen.findByText("산호 파수꾼");
  expect(api.ideas).toHaveBeenLastCalledWith(project.id, expect.objectContaining({
    fixed: { gear: "A sword resembles a minute hand." },
    avoid: ["사라진 분침", "정지한 추"],
  }), expect.any(Function));
  click(/산호 파수꾼/);
  expect(screen.getByText(/A coral guardian/).closest("p")?.textContent).toContain("A sword resembles a minute hand.");
  click("직접 조합");
  screen.getByDisplayValue("✦ 분침 검");
  screen.getByDisplayValue("✦ 파수꾼");
});
