import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { frameAt, PortraitFrame, suggestFrame } from "./PortraitFrame";
import { ArtDirection } from "./ArtDirection";
import { RearPatches } from "./RearPatches";
import { buildBatch, expressionViews, isPortraitView, rearView, reuseDraft, updateReference, type Draft } from "./plan";
import type { Job } from "./api";

const crop = {x: 256, y: 270, size: 320};
const mask = { cx: 500, cy: 440, rx: 210, ry: 180 };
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

  it("keeps rear patches only on mirrored rear views of the same reference", () => {
    const patches = [{ x: 610, y: 200, w: 58, h: 110 }];
    const paired = { ...draft, rearPatches: patches };
    const job = { ...paired, view: rearView, mirrorRear: true, basePrompt: draft.prompt } as unknown as Job;
    expect(buildBatch(reuseDraft(job))).toMatchObject({ mirrorRear: true, rearPatches: patches });
    for (const change of [{ mirrorRear: false }, { views: expressionViews }, { referenceId: null }, { rearPatches: [] }]) {
      expect(buildBatch({ ...paired, ...change })).not.toHaveProperty("rearPatches");
    }
    expect(updateReference(paired, undefined, undefined).rearPatches).toBeUndefined();
  });

  it("draws normalized rear patches on the original and supports undo, reset and size checks", () => {
    const change = vi.fn();
    const props = { src: "source", width: 832, height: 1216, change };
    const { rerender } = render(<RearPatches {...props} />);
    fireEvent.click(screen.getByText(/후면 장비 영역 보존/));
    const source = screen.getByAltText("후면에 보존할 정면 장비 영역");
    Object.defineProperties(source, { naturalWidth: { value: 832 }, naturalHeight: { value: 1216 } });
    fireEvent.load(source);
    const area = source.parentElement!;
    area.setPointerCapture = vi.fn();
    vi.spyOn(area, "getBoundingClientRect").mockReturnValue(new DOMRect(20, 30, 416, 608));
    const draw = (x: number, y: number) => {
      fireEvent.pointerDown(area, { pointerId: 1, button: 0, clientX: 332, clientY: 334 });
      fireEvent.pointerMove(area, { pointerId: 1, clientX: x, clientY: y });
      fireEvent.pointerUp(area, { pointerId: 1, clientX: x, clientY: y });
    };
    draw(330, 331);
    expect(change).not.toHaveBeenCalled();
    draw(228, 10);
    const patch = { x: 500, y: 0, w: 250, h: 500 };
    expect(change).toHaveBeenLastCalledWith([patch]);
    rerender(<RearPatches {...props} patches={Array(6).fill(patch)} />);
    draw(228, 10);
    expect(change).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "마지막 취소" }));
    expect(change).toHaveBeenLastCalledWith(Array(5).fill(patch));
    fireEvent.click(screen.getByRole("button", { name: "전체 초기화" }));
    expect(change).toHaveBeenLastCalledWith([]);
    rerender(<RearPatches {...props} height={832} />);
    expect(screen.getByText(/비율 차이 3%/)).toBeTruthy();
    draw(228, 10);
    expect(change).toHaveBeenCalledTimes(3);
  });

  it("keeps a face mask only on square, cropped portraits of the same reference", () => {
    const masked = { ...draft, faceMask: mask };
    const job = { ...masked, view: expressionViews[0], basePrompt: draft.prompt } as unknown as Job;
    expect(buildBatch(reuseDraft(job))).toMatchObject({ faceMask: mask, portraitCrop: crop });
    for (const change of [{ portraitCrop: null }, { width: 832 }, { views: [rearView] }, { referenceId: null }]) {
      expect(buildBatch({ ...masked, ...change })).not.toHaveProperty("faceMask");
    }
    expect(updateReference(masked, undefined, undefined).faceMask).toBeUndefined();
  });

  it("preserves inherited ornament, weapon shape and anatomical side in separate fields", () => {
    const locks = { ornaments: "silver trim", weapon: "crescent staff", weaponSide: "right hand" };
    const parent = { ...draft, locks } as unknown as Job;
    const change = vi.fn();
    const { rerender } = render(<ArtDirection draft={{ ...draft, locks }} parent={parent} patch={change} />);
    for (const value of [locks.ornaments, locks.weapon]) {
      expect((screen.getByDisplayValue(value) as HTMLInputElement).readOnly).toBe(true);
    }
    expect((screen.getByDisplayValue("오른손") as HTMLSelectElement).disabled).toBe(true);
    rerender(<ArtDirection draft={draft} patch={change} />);
    fireEvent.change(screen.getByLabelText("무기 위치"), { target: { value: "left hip" } });
    expect(change).toHaveBeenCalledWith({ locks: { weaponSide: "left hip" } });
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
    render(<PortraitFrame src="fixture" crop={crop} change={update} square={false} setMask={vi.fn()} />);
    const image = screen.getByAltText("표정의 참조 영역 선택");
    Object.defineProperties(image, {naturalWidth:{value:832}, naturalHeight:{value:1216}});
    fireEvent.load(image);
    expect(screen.getByRole("img", {name:"모델에 적용할 얼굴 참조"}).getAttribute("viewBox")).toBe("256 270 320 320");
    fireEvent.change(screen.getByLabelText("가로 위치"), {target:{value:"125"}});
    expect(update).toHaveBeenCalledWith({...crop, x:125});
    expect((screen.getByLabelText("표정만 변경") as HTMLInputElement).disabled).toBe(true);
    fireEvent.click(screen.getByLabelText("얼굴·어깨 영역 고정"));
    expect(update).toHaveBeenLastCalledWith(null);
  });

  it("opts into a bounded face ellipse and supports centering, resizing and disabling", () => {
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
    const setMask = vi.fn();
    const props = { src: "fixture", crop, square: true, change: vi.fn(), setMask };
    const { rerender } = render(<PortraitFrame {...props} />);
    const source = screen.getByAltText("표정의 참조 영역 선택");
    Object.defineProperties(source, { naturalWidth: { value: 832 }, naturalHeight: { value: 1216 } });
    fireEvent.load(source);
    fireEvent.click(screen.getByLabelText("표정만 변경"));
    expect(setMask).toHaveBeenCalledWith(mask);
    rerender(<PortraitFrame {...props} mask={mask} />);
    const preview = screen.getByRole("img", { name: "모델에 적용할 얼굴 참조" });
    vi.spyOn(preview, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 200, 200));
    fireEvent.click(preview, { clientX: 199, clientY: 0 });
    expect(setMask).toHaveBeenLastCalledWith({ ...mask, cx: 790, cy: 180 });
    fireEvent.change(screen.getByLabelText("세로 반경"), { target: { value: "490" } });
    expect(setMask).toHaveBeenLastCalledWith({ ...mask, ry: 440 });
    fireEvent.click(screen.getByLabelText("표정만 변경"));
    expect(setMask).toHaveBeenLastCalledWith(undefined);
  });
});
