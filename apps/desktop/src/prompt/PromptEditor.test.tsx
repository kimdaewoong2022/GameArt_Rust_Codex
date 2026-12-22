import { useState } from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { api, type Batch, type Project } from "../api";
import { newDraft, type Draft } from "../plan";
import { Workshop } from "../Workshop";
import { PromptEditor } from "./PromptEditor";

const project: Project = {
  id: "studio", version: 1, name: "궤도", genre: "SF", aspect: "16:9",
  style: { palette: "", lighting: "", detail: "", exclusions: "", line: "" },
};
const button = (name: string) => screen.getByRole("button", { name });
const click = (name: string) => fireEvent.click(button(name));
const change = (control: HTMLElement, value: string) => fireEvent.change(control, { target: { value } });
const pick = (field: string, option: string) =>
  change(screen.getByLabelText(field), (screen.getByRole("option", { name: option }) as HTMLOptionElement).value);

function openEditor(values: Partial<Draft> = {}) {
  const draft = { ...newDraft(project, values.kind), ...values };
  const apply = vi.fn<(patch: Partial<Draft>) => void>();
  render(<PromptEditor projectId={project.id} draft={draft} genre={project.genre} apply={apply} />);
  click("자동 편집기");
  return apply;
}

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("keeps pinned details across genres and shuffles, previews ability cues and discards cancelled changes", () => {
  const apply = openEditor();
  const role = screen.getByLabelText("역할") as HTMLSelectElement;
  const gear = screen.getByLabelText("장비") as HTMLSelectElement;
  expect(role.selectedOptions[0].text).toBe("궤도 구조사");
  click("역할 조합 고정");
  pick("게임 장르", "동양 설화");
  expect(gear.selectedOptions[0].text).toBe("깃살 부채");
  click("새 조합");
  expect(role.selectedOptions[0].text).toBe("궤도 구조사");
  expect(gear.selectedOptions[0].text).not.toBe("깃살 부채");
  change(screen.getByLabelText(/추가 문구/), "Keep these details.");
  click("되돌리기");
  expect(gear.selectedOptions[0].text).toBe("깃살 부채");
  expect(screen.getByLabelText(/추가 문구/)).toHaveProperty("value", "Keep these details.");
  change(screen.getByRole("slider", { name: "마력" }), "3");
  screen.getByText(/interlocking glyphs/);
  click("취소");
  expect(apply).not.toHaveBeenCalled();
  click("자동 편집기");
  expect(button("역할 조합 고정").getAttribute("aria-pressed")).toBe("false");
  expect(screen.queryByText(/interlocking glyphs/)).toBeNull();
});

it("updates one block between manual and trend text, then submits the preview without editor state", async () => {
  vi.spyOn(api, "references").mockResolvedValue([]);
  vi.spyOn(api, "preview").mockImplementation(async (_, batch) => [
    { index: 0, view: "", seed: batch.seeds[0], prompt: batch.prompt, selected: true },
  ]);
  const submit = vi.fn<(batch: Batch) => void>();
  const original = "Watch the horizon.\nPaper grain.";
  function Studio() {
    const [draft, setDraft] = useState<Draft>(() => ({
      ...newDraft(project), prompt: original, sourcePrompt: "Watch the horizon.", trendIds: ["paper"],
    }));
    return <Workshop project={project} jobs={[]} draft={draft} setDraft={setDraft} switchKind={vi.fn()}
      busy={false} ready={false} paused={false} settings={vi.fn()} onSubmit={submit} />;
  }
  render(<Studio />);
  const prompt = screen.getByLabelText(/프롬프트 영문/) as HTMLTextAreaElement;
  click("자동 편집기");
  expect(button("기존 문구에 추가").getAttribute("aria-pressed")).toBe("true");
  change(screen.getByLabelText(/추가 문구/), "Three bells.");
  click("프롬프트 적용");
  expect(prompt.value.startsWith(original + "\n")).toBe(true);
  expect(prompt.value.endsWith("Three bells.")).toBe(true);
  const edited = prompt.value + "\nKeep the border clear.";
  change(prompt, edited);
  click("자동 편집기");
  expect(button("자동 문구만 수정").getAttribute("aria-pressed")).toBe("true");
  change(screen.getByLabelText(/추가 문구/), "Two bells.");
  expect(screen.getByText(/Two bells\./).closest("p")?.textContent).toBe(edited.replace("Three bells.", "Two bells."));
  click("프롬프트 적용");
  expect(prompt.value).toBe(edited.replace("Three bells.", "Two bells."));
  fireEvent.click(await screen.findByRole("button", { name: "1건 시뮬레이션 시작" }));
  const batch = submit.mock.calls[0][0];
  expect(batch).toMatchObject({ prompt: prompt.value, trendIds: ["paper"] });
  expect(batch).not.toHaveProperty("promptSession");
  expect(batch).not.toHaveProperty("sourcePrompt");
  expect(api.preview).toHaveBeenLastCalledWith(project.id, batch);
});

it("blocks an oversized append and removes trend selections only after explicit replacement", () => {
  const apply = openEditor({ prompt: "가".repeat(4000), sourcePrompt: "old", trendIds: ["paper"] });
  expect(screen.getByRole("alert").textContent).toContain("4,000");
  expect(button("프롬프트 적용")).toHaveProperty("disabled", true);
  click("전체 교체");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(apply).not.toHaveBeenCalled();
  click("프롬프트 적용");
  expect(apply.mock.calls[0][0]).toMatchObject({
    prompt: expect.stringContaining("orbital rescue specialist"), trendIds: [], sourcePrompt: undefined,
  });
});

it("offers background landmarks while leaving the existing play area to the workshop", () => {
  const apply = openEditor({ kind: "background", scene: { playArea: "clear bridge" } });
  expect(screen.queryByRole("slider")).toBeNull();
  expect(screen.queryByRole("combobox", { name: "시점과 플레이 영역" })).toBeNull();
  pick("랜드마크", "고래뼈 등대");
  click("프롬프트 적용");
  const prompt = apply.mock.calls[0][0].prompt;
  expect(prompt).toContain("whale ribs");
  expect(prompt).not.toContain("branching trail");
});

it("excludes locked gear from reference edits and limits the change to the selected target", () => {
  const apply = openEditor({ referenceId: "ref", locks: { equipment: "lantern" } });
  expect(screen.queryByRole("button", { name: "장비" })).toBeNull();
  click("의상");
  pick("의상", "누빔 앞치마");
  click("프롬프트 적용");
  const patch = apply.mock.calls[0][0];
  expect(patch.prompt).toContain("Change only the clothing");
  expect(patch.prompt).toContain("quilted apron");
  expect(patch).not.toHaveProperty("locks");
});
