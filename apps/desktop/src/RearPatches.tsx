import { useState, type PointerEvent } from "react";
import { RotateCcw, Undo2 } from "lucide-react";
import type { RearPatch } from "./api";

const limit = 6;
type Point = { x: number; y: number };

function point(event: PointerEvent<HTMLDivElement>): Point {
  const bounds = event.currentTarget.getBoundingClientRect();
  const unit = (n: number) => Math.min(1000, Math.max(0, Math.round(n * 1000)));
  return { x: unit((event.clientX - bounds.left) / bounds.width), y: unit((event.clientY - bounds.top) / bounds.height) };
}

function rectangle(a: Point, b: Point): RearPatch {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
}

export function RearPatches({ src, width, height, patches = [], change, outfit = false }: {
  src: string; width: number; height: number; patches?: RearPatch[]; change: (patches: RearPatch[]) => void; outfit?: boolean;
}) {
  const [size, setSize] = useState<{ w: number; h: number }>();
  const [drag, setDrag] = useState<{ start: Point; end: Point; id: number }>();
  const [tiny, setTiny] = useState(false);
  const mismatch = size && Math.abs(width * size.h - height * size.w) * 100 > height * size.w * 3;
  const active = size && !mismatch && patches.length < limit;
  const shown = drag ? [...patches, rectangle(drag.start, drag.end)] : patches;
  return <details className="rear-patches">
    <summary>{outfit ? "의상 편집 영역 · 선택 사항" : "후면 장비 영역 보존"} <small>{patches.length} / {limit}</small></summary>
    {outfit ? <>
      <p>바꿀 옷 둘레에 6px 이상 여유를 두고 드래그하세요. 선택한 영역 밖은 기준본을 유지합니다.</p>
      <p>전체 의상을 바꾸려면 영역을 비워 두세요. 머리 주변은 보호하지만 배경이나 손, 장비도 달라질 수 있습니다.</p>
    </> : <>
      <p>정면 원본에서 무기나 장식을 드래그하세요. 선택 영역을 좌우 반전해 후면에 옮기고 가장자리 4px를 부드럽게 섞습니다.</p>
      <p>대상 둘레에 4px 이상 여유를 두고 손과 몸통을 피하세요. 자세가 달라지면 정면의 일부가 남을 수 있습니다. 밝은 단색 배경은 종이색과 경계에 걸친 가는 자루의 연결을 보정합니다.</p>
    </>}
    <div className="patch-image" data-active={!!active} style={{ width: size && 58 * size.w / size.h + "vh" }}
      onPointerDown={e => {
        if (!active || drag || e.button !== 0 || e.currentTarget.closest("fieldset:disabled")) return;
        const start = point(e);
        e.currentTarget.setPointerCapture(e.pointerId);
        setDrag({ start, end: start, id: e.pointerId });
        setTiny(false);
      }}
      onPointerMove={e => {
        if (drag && drag.id === e.pointerId) setDrag({ ...drag, end: point(e) });
      }}
      onPointerUp={e => {
        if (!drag || drag.id !== e.pointerId) return;
        setDrag(undefined);
        if (!active) return;
        const patch = rectangle(drag.start, point(e));
        if (patch.w < 10 || patch.h < 10) setTiny(true);
        else change([...patches, patch]);
      }}
      onLostPointerCapture={e => { if (e.pointerId === drag?.id) setDrag(undefined); }}>
      <img src={src} alt={outfit ? "의상을 바꿀 영역 선택" : "후면에 보존할 정면 장비 영역"} draggable={false}
        onLoad={e => setSize({ w: e.currentTarget.naturalWidth, h: e.currentTarget.naturalHeight })} />
      {shown.map(({ x, y, w, h }, i) => <span key={i} style={{
        left: x / 10 + "%", top: y / 10 + "%", width: w / 10 + "%", height: h / 10 + "%",
      }} />)}
    </div>
    {mismatch && <p className="warn">생성 크기를 기준본({size.w} × {size.h}px)과 가로세로 비율 차이 3% 이내로 맞추세요.</p>}
    {tiny && <p className="warn">너비와 높이를 각각 원본의 1% 이상 선택하세요.</p>}
    <div className="row">
      <small>{patches.length === limit ? "최대 6개까지 선택할 수 있습니다." : "정면 원본"}</small>
      <button className="text-link" disabled={!patches.length} onClick={() => change(patches.slice(0, -1))}>
        <Undo2 />마지막 취소
      </button>
      <button className="text-link" disabled={!patches.length} onClick={() => change([])}><RotateCcw />전체 초기화</button>
    </div>
  </details>;
}
