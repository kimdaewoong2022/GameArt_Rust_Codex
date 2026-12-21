import { useState } from "react";
import { Focus, RotateCcw } from "lucide-react";
import type { Batch } from "./api";
import "./portrait.css";

type Crop = NonNullable<Batch["portraitCrop"]>;
type Size = { w: number; h: number };
const clamp = (n: number, max: number) => Math.round(Math.max(0, Math.min(max, n)));

export function frameAt(bounds: Size, size: number, cx: number, cy: number): Crop {
  const side = clamp(Math.max(64, size), Math.min(bounds.w, bounds.h));
  return { size: side, x: clamp(cx - side / 2, bounds.w - side), y: clamp(cy - side / 2, bounds.h - side) };
}

// A simple paper background lets us estimate the head from a standing silhouette.
// Do not guess the face in a landscape, a close-up or a complex background.
export function suggestFrame({ w, h }: Size, pixels: Uint8ClampedArray, sw: number, sh: number): Crop | null {
  if (w >= h || w < 64 || pixels.length !== sw * sh * 4) return null;
  const different = (i: number) => Math.max(...[0, 1, 2].map(c => Math.abs(pixels[i + c] - pixels[c]))) > 55;
  let left = sw, right = 0, top = sh, bottom = 0, edges = 0;
  for (let y = 0; y < sh; y++) {
    let first = sw, last = -1, hits = 0;
    for (let x = 0; x < sw; x++) {
      if (!different(4 * (y * sw + x))) continue;
      if (x === 0 || y === 0 || x === sw - 1 || y === sh - 1) edges++;
      first = Math.min(first, x); last = x; hits++;
    }
    if (hits < Math.max(2, sw * .015)) continue;
    top = Math.min(top, y); bottom = y;
    left = Math.min(first, left); right = Math.max(last, right);
  }
  const height = h * (bottom + 1 - top) / sh;
  if (edges > (sw + sh) * .05 || height < h * .36 || (right - left) * w / sw > height * .85) return null;
  const size = Math.round(height * .44 / 16) * 16;
  return frameAt({ w, h }, size, (left + right + 1) * w / (2 * sw), top * h / sh + .39 * size);
}

function estimate(image: HTMLImageElement, bounds: Size) {
  const sample = document.createElement("canvas");
  const ratio = Math.min(1, 320 / Math.max(bounds.w, bounds.h));
  sample.width = Math.round(ratio * bounds.w);
  sample.height = Math.round(ratio * bounds.h);
  const context = sample.getContext("2d");
  if (!context) return null;
  context.drawImage(image, 0, 0, sample.width, sample.height);
  return suggestFrame(bounds, context.getImageData(0, 0, sample.width, sample.height).data, sample.width, sample.height);
}

export function PortraitFrame({ src, crop, change }: {
  src: string; crop: Batch["portraitCrop"]; change: (crop: Crop | null) => void;
}) {
  const [bounds, setBounds] = useState<Size>();
  const [suggestion, suggest] = useState<Crop | null>(null);
  const minSide = bounds ? Math.min(bounds.w, bounds.h) : 0;
  const initial = bounds && (suggestion || frameAt(bounds, minSide * .6, bounds.w / 2, bounds.h * .34));
  return <div className="portrait-frame">
    <div className="row">
      <label className="flex"><input type="checkbox" checked={!!crop} disabled={minSide < 64}
        onChange={e => change(e.target.checked && initial ? initial : null)} />얼굴·어깨 영역 고정</label>
      {crop && initial && <button type="button" className="text-link" onClick={() => change(initial)}>
        <RotateCcw />초기 위치
      </button>}
    </div>
    <div className="portrait-preview" hidden={!crop}>
      <div className="portrait-source">
        <img src={src} alt="표정의 참조 영역 선택" onLoad={e => {
          const image = e.currentTarget;
          const dims = { w: image.naturalWidth, h: image.naturalHeight };
          setBounds(dims);
          const proposed = estimate(image, dims);
          suggest(proposed);
          if (crop === undefined) change(proposed);
        }} onClick={e => {
          if (!bounds || !crop) return;
          const b = e.currentTarget.getBoundingClientRect();
          change(frameAt(bounds, crop.size, (e.clientX - b.left) * bounds.w / b.width, (e.clientY - b.top) * bounds.h / b.height));
        }} />
        {crop && bounds && <span style={{ left: crop.x * 100 / bounds.w + "%", top: crop.y * 100 / bounds.h + "%",
          width: crop.size * 100 / bounds.w + "%", height: crop.size * 100 / bounds.h + "%" }} />}
      </div>
      {crop && bounds && <>
        <svg viewBox={[crop.x, crop.y, crop.size, crop.size].join(" ")} role="img" aria-label="모델에 적용할 얼굴 참조">
          <image href={src} width={bounds.w} height={bounds.h} />
        </svg>
        <div>
          <small className="flex"><Focus />{crop.size} × {crop.size}px</small>
          <label>크기<input type="range" min={64} max={minSide} value={crop.size}
            onChange={e => change(frameAt(bounds, +e.target.value, crop.x + crop.size / 2, crop.y + crop.size / 2))} /></label>
          <label>가로 위치<input type="range" min={0} max={bounds.w - crop.size} value={crop.x}
            onChange={e => change({ ...crop, x: +e.target.value })} /></label>
          <label>세로 위치<input type="range" min={0} max={bounds.h - crop.size} value={crop.y}
            onChange={e => change({ ...crop, y: +e.target.value })} /></label>
        </div>
      </>}
    </div>
    <p>{crop ? "왼쪽 사진을 눌러 중심을 옮기세요. 머리와 옷깃이 모두 보이는지 확인하세요." :
      "현재 전체 이미지를 참조합니다. 영역을 지정하면 초상화와 표정에만 적용됩니다."}</p>
  </div>;
}
