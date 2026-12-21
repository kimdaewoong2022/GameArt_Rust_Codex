import { LockKeyhole, LockKeyholeOpen, X } from "lucide-react";
import type { Job, Kind } from "./api";
import type { Draft } from "./plan";

const fields: Record<Kind, Record<string, [string, string]>> = {
  character: {
    body: ["외형", "athletic build"], proportions: ["비율", "six heads tall"], face: ["얼굴", "round face, amber eyes"],
    hair: ["머리", "short silver hair"], headwear: ["모자·후드", "mustard yellow hood worn up"],
    outfit: ["의상", "green overcoat"], equipment: ["장비", "brass lantern clipped to the belt"],
    colors: ["색상", "moss green and ochre"], orientation: ["본인 기준 좌우", "lantern on the left hip"],
  },
  background: {
    place: ["장소", "fishing village"], camera: ["시점", "side view"], time: ["시간대", "afternoon"],
    weather: ["날씨", "thin fog"], perspective: ["원근", "one-point perspective"], foreground: ["전경", "pine grove"],
    middle: ["중경", "village roofs"], distance: ["원경", "distant cliffs"], playArea: ["플레이 영역", "clear path in the lower quarter"],
  },
};

export function directionSummary(job: Job) {
  return Object.entries({ ...job.scene, ...job.locks }).map(([key, value]) =>
    `${fields[job.kind][key]?.[0] ?? key}${job.locks?.[key] ? " (고정)" : ""} · ${value}`).join("\n");
}

export function ArtDirection({ draft, parent, patch }: {
  draft: Draft;
  parent?: Job;
  patch: (values: Partial<Draft>) => void;
}) {
  const { kind, locks = {}, scene = {} } = draft;
  const character = kind === "character";
  const count = Object.values(locks).filter(value => value.trim()).length;
  const toggle = (key: string) => {
    const changed = { locks: { ...locks }, scene: { ...scene } };
    const [from, to] = key in locks ? [changed.locks, changed.scene] : [changed.scene, changed.locks];
    to[key] = from[key] ?? "";
    delete from[key];
    patch(changed);
  };
  return <div className="direction">
    {draft.parentJobId && <p className="accent">기준본 {draft.parentJobId.slice(0, 8)} · 기준본에서 고정한 값은 유지됩니다.</p>}
    {draft.revisionOf && <div className="row">
      <p className="warn">수정 대상 {draft.revisionOf.slice(0, 8)} · 검수 지시를 최종 문구에서 확인하세요.</p>
      <button className="icon" title="수정 연결 해제" aria-label="수정 연결 해제" onClick={() => patch({ revisionOf: undefined })}><X /></button>
    </div>}
    <details>
      <summary>{character ? "캐릭터 고정 요소" : "배경 구도와 플레이 영역"} <small>고정 {count}개</small></summary>
      <p>{character ? "캐릭터 본인의 좌우를 기준으로 적으세요. 장비의 고정 방식과 모자·후드의 색과 착용 상태를 따로 지정할 수 있습니다." :
        "장면 설명은 영문으로 입력하세요. 자물쇠를 누르면 파생 작업에도 같은 값을 유지합니다."}</p>
      <div className="form-grid">
        {Object.entries(fields[kind]).map(([key, [label, placeholder]]) => {
          const inherited = parent?.locks?.[key];
          const locked = character || key in locks;
          return <div key={key}>
            <label htmlFor={`art-${key}`}>{label}{inherited && <small>기준본 고정</small>}</label>
            <div className="flex">
              <input id={`art-${key}`} maxLength={500} readOnly={!!inherited} placeholder={placeholder}
                value={inherited || (locked ? locks : scene)[key] || ""} onChange={e => patch(
                  locked ? { locks: { ...locks, [key]: e.target.value } } : { scene: { ...scene, [key]: e.target.value } },
                )} />
              {!character && <button className={`icon ${locked ? "accent" : ""}`} disabled={!!inherited}
                aria-label={label + " 고정"} aria-pressed={locked} onClick={() => toggle(key)}>
                {locked ? <LockKeyhole /> : <LockKeyholeOpen />}
              </button>}
            </div>
          </div>;
        })}
      </div>
    </details>
  </div>;
}
