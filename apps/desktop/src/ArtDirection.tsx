import { LockKeyhole, LockKeyholeOpen, X } from "lucide-react";
import { Fragment } from "react";
import type { Job, Kind } from "./api";
import { activeLocks, clothingLocks, type Draft } from "./plan";

const fields: Record<Kind, Record<string, [string, string]>> = {
  character: {
    body: ["외형", "athletic build"], proportions: ["비율", "six heads tall"], face: ["얼굴", "round face, amber eyes"],
    hair: ["머리", "short silver hair"], headwear: ["모자·후드", "mustard yellow hood worn up"],
    outfit: ["의상", "green overcoat"], ornaments: ["의상 장식", "three brass buttons, gold trim on both cuffs"],
    colors: ["색상", "moss green and ochre"],
    weapon: ["무기 형태", "long staff with a crescent tip and a blue gem"], weaponSide: ["무기 위치", "선택 안 함"],
    equipment: ["장비", "brass lantern clipped to the belt"],
    orientation: ["본인 기준 좌우", "lantern on the left hip"],
  },
  background: {
    place: ["장소", "fishing village"], camera: ["시점", "side view"], time: ["시간대", "afternoon"],
    weather: ["날씨", "thin fog"], perspective: ["원근", "one-point perspective"], foreground: ["전경", "pine grove"],
    middle: ["중경", "village roofs"], distance: ["원경", "distant cliffs"], playArea: ["플레이 영역", "clear path in the lower quarter"],
  },
};

const weaponPositions: Record<string, string> = {
  "left hand": "왼손", "right hand": "오른손", "left hip": "왼쪽 허리", "right hip": "오른쪽 허리", back: "등",
};

export function directionSummary(job: Job) {
  return Object.entries({ ...job.scene, ...job.locks }).map(([key, value]) =>
    `${fields[job.kind][key]?.[0] ?? key}${job.locks?.[key] ? " (고정)" : ""} · ${value}`).join("\n");
}

export function LockedDetails({ job }: { job: Job }) {
  const locks = job.locks ?? {};
  const keys = ["ornaments", "weapon", "weaponSide", "equipment", "orientation"].filter(key => locks[key]);
  if (job.kind !== "character" || !keys.length) return null;
  return <details className="direction">
    <summary>장식·무기·장비 대조 <small>고정 {keys.length}개</small></summary>
    {keys.map(key => {
      const value = locks[key];
      const position = key === "weaponSide" && Object.hasOwn(weaponPositions, value);
      return <p key={key} className="readable"><strong>{fields.character[key][0]}</strong> · {position ? weaponPositions[value] : value}</p>;
    })}
  </details>;
}

export function ArtDirection({ draft, parent, patch }: {
  draft: Draft;
  parent?: Job;
  patch: (values: Partial<Draft>) => void;
}) {
  const { kind, locks = {}, scene = {} } = draft;
  const character = kind === "character";
  const changingClothes = draft.identity?.mode === "outfit";
  const count = Object.values(activeLocks({ identity: draft.identity, locks: { ...locks, ...parent?.locks } }) ?? {})
    .filter(value => value.trim()).length;
  const toggle = (key: string) => {
    const changed = { locks: { ...locks }, scene: { ...scene } };
    const [from, to] = key in locks ? [changed.locks, changed.scene] : [changed.scene, changed.locks];
    to[key] = from[key] ?? "";
    delete from[key];
    patch(changed);
  };
  return <div className="direction">
    {draft.parentJobId && <p className="accent">기준본 {draft.parentJobId.slice(0, 8)} · {changingClothes
      ? "의상·장식·색상 외의 고정 요소는 유지됩니다." : "기준본에서 고정한 값은 유지됩니다."}</p>}
    {draft.revisionOf && <div className="row">
      <p className="warn">수정 대상 {draft.revisionOf.slice(0, 8)} · 검수 지시를 최종 문구에서 확인하세요.</p>
      <button className="icon" title="수정 연결 해제" aria-label="수정 연결 해제" onClick={() => patch({ revisionOf: undefined })}><X /></button>
    </div>}
    <details>
      <summary>{character ? "캐릭터 고정 요소" : "배경 구도와 플레이 영역"} <small>고정 {count}개</small></summary>
      <p>{character ? "얼굴과 머리의 특징, 체형과 비율을 적으세요. 장비의 좌우는 캐릭터 본인을 기준으로 합니다." :
        "장면 설명은 영문으로 입력하세요. 자물쇠를 누르면 파생 작업에도 같은 값을 유지합니다."}</p>
      <div className="form-grid">
        {Object.entries(fields[kind]).map(([key, [label, placeholder]]) => {
          if (changingClothes && clothingLocks.includes(key)) return null;
          const inherited = parent?.locks?.[key];
          const locked = character || key in locks;
          const value = inherited || (locked ? locks : scene)[key] || "";
          const heading = key === "body" ? "인물 고정" : key === "outfit" ? "의상 고정" : key === "weapon" ? "장비 고정" : "";
          return <Fragment key={key}>
            {heading && <strong className="span accent">{heading}</strong>}
            <div>
            <label htmlFor={`art-${key}`}>{label}{inherited && <small>기준본 고정</small>}</label>
            <div className="flex">
              {key === "weaponSide" ? <select id="art-weaponSide" disabled={!!inherited} value={value}
                onChange={e => patch({ locks: { ...locks, weaponSide: e.target.value } })}>
                <option value="">{placeholder}</option>
                {Object.entries(weaponPositions).map(([id, name]) => <option key={id} value={id}>{name}</option>)}
                {value && !Object.hasOwn(weaponPositions, value) && <option>{value}</option>}
              </select> : <input id={`art-${key}`} maxLength={500} readOnly={!!inherited} placeholder={placeholder}
                value={value} onChange={e => patch(
                  locked ? { locks: { ...locks, [key]: e.target.value } } : { scene: { ...scene, [key]: e.target.value } },
                )} />}
              {!character && <button className={`icon ${locked ? "accent" : ""}`} disabled={!!inherited}
                aria-label={label + " 고정"} aria-pressed={locked} onClick={() => toggle(key)}>
                {locked ? <LockKeyhole /> : <LockKeyholeOpen />}
              </button>}
            </div>
            </div>
          </Fragment>;
        })}
      </div>
    </details>
  </div>;
}
