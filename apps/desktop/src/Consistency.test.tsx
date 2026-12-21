import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { frameAt, PortraitFrame, suggestFrame } from "./PortraitFrame";
import { buildBatch, expressionViews, isPortraitView, rearView, reuseDraft, updateReference, type Draft } from "./plan";
import type { Job } from "./api";

const crop = {x: 256, y: 270, size: 320};
const draft: Draft = {
  batchId: "batch", version: 1, prompt: "Keep the same character.", kind: "character", mode: "real",
  referenceId: "ref", parentJobId: "base", width: 1024, height: 1024, views: [rearView, ...expressionViews],
  portraitCrop: crop, seed: "10", count: 1, excluded: [],
};

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

describe("reference presets", () => {
  it("scopes camera transforms to the selected reference presets and clears stale settings on switch", () => {
    expect(expressionViews).toHaveLength(3);
    expect(expressionViews.every(isPortraitView)).toBe(true);
    expect(buildBatch(draft)).toMatchObject({ mirrorRear: true, portraitCrop: crop });
    const plain = buildBatch({ ...draft, mirrorRear: true, views: [""] });
    expect(plain).not.toHaveProperty("mirrorRear");
    expect(plain).not.toHaveProperty("portraitCrop");
    expect(buildBatch({ ...draft, mirrorRear: false })).toHaveProperty("mirrorRear", false);
    const detached = updateReference(draft, undefined, undefined);
    expect(buildBatch(detached)).not.toHaveProperty("portraitCrop");
    expect(buildBatch(detached)).not.toHaveProperty("mirrorRear");
    expect(buildBatch({ ...draft, kind: "background" })).not.toHaveProperty("mirrorRear");
  });

  it("preserves explicit crop and original rear orientation on reuse", () => {
    const job = { ...draft, view: expressionViews[0], basePrompt: draft.prompt } as unknown as Job;
    expect(buildBatch(reuseDraft(job))).toHaveProperty("portraitCrop", crop);
    expect(buildBatch(reuseDraft({ ...job, view: rearView, mirrorRear: false }))).toHaveProperty("mirrorRear", false);
  });

  it("suggests a bounded head frame only for isolated vertical silhouettes", () => {
    const data = new Uint8ClampedArray(100 * 160 * 4).fill(255);
    const bounds = { w: 1000, h: 1600 };
    expect(suggestFrame(bounds, data, 100, 160)).toBeNull();
    for (let y=32; y<132; y++) data.fill(0, (y * 100 + 30)*4, (y * 100 + 70)*4);
    const frame = suggestFrame(bounds, data, 100, 160)!;
    expect(frame.x + frame.size / 2).toBe(500);
    expect(frame.y).toBeLessThan(320);
    expect(frame.y + frame.size).toBeLessThan(800);
    expect(suggestFrame({ w: 1600, h: 1000 }, data, 100, 160)).toBeNull();
    expect(frameAt(bounds, 1200, -30, 1650)).toEqual({ x:0, y:600, size:1000 });
  });

  it("previews the actual square and lets the user reposition or disable it", () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const update = vi.fn();
    render(<PortraitFrame src="fixture" crop={crop} change={update} />);
    const image = screen.getByAltText("표정의 참조 영역 선택");
    Object.defineProperties(image, {naturalWidth:{value:832}, naturalHeight:{value:1216}});
    fireEvent.load(image);
    expect(screen.getByRole("img", {name:"모델에 적용할 얼굴 참조"}).getAttribute("viewBox")).toBe("256 270 320 320");
    fireEvent.change(screen.getByLabelText("가로 위치"), {target:{value:"125"}});
    expect(update).toHaveBeenCalledWith({...crop, x:125});
    fireEvent.click(screen.getByRole("checkbox"));
    expect(update).toHaveBeenLastCalledWith(null);
  });
});
