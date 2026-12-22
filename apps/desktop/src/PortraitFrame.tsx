import { useState } from "react";
import { Focus, RotateCcw } from "lucide-react";
import type { Batch, FaceMask } from "./api";
import { expressionMask } from "./plan";
import "./portrait.css";

type Crop = NonNullable<Batch["portraitCrop"]>;
type Size = { w: number; h: number };
const clamp = (n: number, max: number) => Math.round(Math.max(0, Math.min(max, n)));
const defaultMask: FaceMask = { cx: 500, cy: 440, rx: 210, ry: 180 };

function MaskControls({ mask, change }: { mask: FaceMask; change: (mask: FaceMask) => void }) {
  const { cx, cy, rx, ry } = mask;
  const controls = [
    ["cx", "얼굴 중심 가로", rx, 1000 - rx], ["cy", "얼굴 중심 세로", ry, 1000 - ry],
    ["rx", "가로 반경", 30, Math.min(cx, 1000 - cx)], ["ry", "세로 반경", 30, Math.min(cy, 1000 - cy)],
  ] as const;
  return <div className="mask-controls">
    {controls.map(([key, label, min, max]) =>
      <label key={key}><span>{label} <small>{mask[key] / 10}%</small></span>
        <input type="range" aria-label={label} min={min} max={max} value={mask[key]}
          aria-valuetext={mask[key] / 10 + "%"} onChange={e => change({ ...mask, [key]: +e.target.value })} />
      </label>)}
    <button type="button" className="text-link" onClick={() => change(defaultMask)}><RotateCcw />타원 초기화</button>
  </div>;
}

export function frameAt(bounds: Size, size: number, cx: number, cy: number): Crop {
  const side = clamp(Math.max(64, size), Math.min(bounds.w, bounds.h));
  return { size: side, x: clamp(cx - side / 2, bounds.w - side), y: clamp(cy - side / 2, bounds.h - side) };
}

// A simple paper background lets us estimate the head from a standing silhouette.
// Do not guess the face in a landscape, a close-up or a complex background.
export function suggestFrame({ w, h }: Size, pixels: Uint8ClampedArray, sw: number, sh: number, head = false): Crop | null {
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
  if (head) {
    // A dedicated second reference should include the head and as little clothing as possible.
    const side = Math.round(height * .215 / 16) * 16;
    return frameAt({ w, h }, side, (left + right + 1) * w / (2 * sw), top * h / sh + .42 * side);
  }
  const size = Math.round(height * .44 / 16) * 16;
  return frameAt({ w, h }, size, (left + right + 1) * w / (2 * sw), top * h / sh + .39 * size);
}

function estimate(image: HTMLImageElement, bounds: Size, head = false) {
  const sample = document.createElement("canvas");
  const ratio = Math.min(1, 320 / Math.max(bounds.w, bounds.h));
  sample.width = Math.round(ratio * bounds.w);
  sample.height = Math.round(ratio * bounds.h);
  const context = sample.getContext("2d");
  if (!context) return null;
  context.drawImage(image, 0, 0, sample.width, sample.height);
  return suggestFrame(bounds, context.getImageData(0, 0, sample.width, sample.height).data, sample.width, sample.height, head);
}

export function initialHead(image: HTMLImageElement) {
  const bounds = { w: image.naturalWidth, h: image.naturalHeight };
  const { w, h } = bounds;
  if (Math.min(w, h) < 64) return null;
  return estimate(image, bounds, true) ?? frameAt(bounds, Math.min(w * .4, h * .22), w / 2, h * .16);
}

export function PortraitFrame({ src, crop, change, square, mask, setMask, head, expression }: {
  src: string; crop: Batch["portraitCrop"]; change: (crop: Crop | null) => void;
} & ({ head: true; square?: never; mask?: never; setMask?: never; expression?: boolean }
  | { head?: false; square: boolean; mask?: FaceMask; setMask: (mask?: FaceMask) => void; expression?: never })) {
  const [bounds, setBounds] = useState<Size>();
  const [suggestion, suggest] = useState<Crop | null>(null);
  const minSide = bounds ? Math.min(bounds.w, bounds.h) : 0;
  const guide = expression ? expressionMask : mask;
  const initial = bounds && (suggestion || frameAt(bounds, minSide * .6, bounds.w / 2, bounds.h * .34));
  return <div className="portrait-frame">
    <div className="row">
      {head ? <strong className="flex"><Focus />얼굴 참조 영역</strong> :
        <label className="flex"><input type="checkbox" checked={!!crop} disabled={minSide < 64}
          onChange={e => change(e.target.checked && initial ? initial : null)} />얼굴·어깨 영역 고정</label>}
      {crop && initial && <button type="button" className="text-link" onClick={() => change(initial)}>
        <RotateCcw />초기 위치
      </button>}
    </div>
    <div className={mask ? "portrait-preview masking" : "portrait-preview"} hidden={!crop}>
      <div className="portrait-source">
        <img src={src} alt={head ? "동일 인물의 얼굴 영역 선택" : "표정의 참조 영역 선택"} onLoad={e => {
          const image = e.currentTarget;
          const dims = { w: image.naturalWidth, h: image.naturalHeight };
          setBounds(dims);
          const proposed = head ? initialHead(image) : estimate(image, dims);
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
        <svg viewBox={[crop.x, crop.y, crop.size, crop.size].join(" ")} role="img" aria-label="모델에 적용할 얼굴 참조"
          onClick={e => {
            if (!mask) return;
            const b = e.currentTarget.getBoundingClientRect();
            const cx = mask.rx + clamp((e.clientX - b.left) * 1000 / b.width - mask.rx, 1000 - 2 * mask.rx);
            const cy = mask.ry + clamp((e.clientY - b.top) * 1000 / b.height - mask.ry, 1000 - 2 * mask.ry);
            setMask({ ...mask, cx, cy });
          }}>
          <image href={src} width={bounds.w} height={bounds.h} />
          {guide && <g transform={`translate(${crop.x} ${crop.y}) scale(${crop.size / 1000})`} fill="none">
            <ellipse {...guide} stroke="#161331" strokeWidth={3} vectorEffect="non-scaling-stroke" />
            <ellipse {...guide} stroke="#94ffe8" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
            <ellipse {...guide} rx={guide.rx * .8} ry={guide.ry * .8} stroke="#3c2f69" strokeDasharray="3 3"
              strokeWidth={1} vectorEffect="non-scaling-stroke" />
          </g>}
        </svg>
        <div className="crop-controls">
          <small className="flex"><Focus />{crop.size} × {crop.size}px</small>
          <label>크기<input type="range" min={64} max={minSide} value={crop.size}
            onChange={e => change(frameAt(bounds, +e.target.value, crop.x + crop.size / 2, crop.y + crop.size / 2))} /></label>
          <label>가로 위치<input type="range" min={0} max={bounds.w - crop.size} value={crop.x}
            onChange={e => change({ ...crop, x: +e.target.value })} /></label>
          <label>세로 위치<input type="range" min={0} max={bounds.h - crop.size} value={crop.y}
            onChange={e => change({ ...crop, y: +e.target.value })} /></label>
        </div>
        {mask && <MaskControls mask={mask} change={setMask} />}
      </>}
    </div>
    {expression ? <p>왼쪽 그림에서 얼굴 위치와 크기를 조절해 눈썹과 입을 점선 안에 맞추세요. 실선 바깥은 기준본의 의상과 포즈를 그대로 유지합니다.</p>
      : head ? <p>왼쪽 원본에서 얼굴을 누르고 크기를 조절하세요. 정수리부터 턱까지 넣고 옷깃과 어깨는 가급적 제외하세요.</p> : crop ? <>
      <p>왼쪽 원본을 눌러 참조 중심을 옮기세요. 머리와 옷깃이 모두 보이는지 확인하세요.</p>
      <label className="flex mask-option"><input type="checkbox" checked={!!mask} disabled={!square}
        onChange={e => setMask(e.target.checked ? defaultMask : undefined)} />표정만 변경</label>
      <p>{!square ? "생성 크기를 정방형으로 선택하면 얼굴만 바꿀 수 있습니다." : mask
        ? "얼굴을 눌러 타원을 옮기고 눈썹과 입이 점선 안에 들도록 조절하세요. 점선 안은 생성 결과를 쓰고, 경계에서 부드럽게 연결합니다. 실선 밖은 확대한 기준본을 유지합니다."
        : "표정이 바뀌어도 얼굴 주변의 의상과 장식을 그대로 유지합니다."}</p>
    </> : <p>현재 전체 이미지를 참조합니다. 영역을 지정하면 초상화와 표정에만 적용됩니다.</p>}
  </div>;
}
