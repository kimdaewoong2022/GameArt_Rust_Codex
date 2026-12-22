import * as Dialog from "@radix-ui/react-dialog";
import { useEffect, useRef, useState, type CSSProperties } from "react";
import {
  Ban, Check, ChevronDown, Cpu, Dices, Feather, LockKeyhole, Pin, RotateCcw, Shuffle, Sparkles, WandSparkles, X,
} from "lucide-react";
import { kinds, promptLength, type Draft } from "../plan";
import type { Style } from "../api";
import { choices, type Field } from "./catalog";
import { IdeaPanel, ideaModelName } from "./IdeaPanel";
import {
  abilities, compose, initialRecipe, names, nextPick, palettes, propose, remix, styleWarning,
  MODEL_PICK, type Context, type Recipe,
} from "./compose";
import "./editor.css";

interface EditorProps {
  projectId: string;
  draft: Draft;
  genre: string;
  style?: Style;
  apply: (patch: Partial<Draft>) => void;
}

export function PromptEditor(props: EditorProps) {
  const [open, setOpen] = useState(false);
  return <Dialog.Root open={open} onOpenChange={setOpen}>
    <Dialog.Trigger asChild>
      <button className="prompt-trigger"><WandSparkles />자동 편집기</button>
    </Dialog.Trigger>
    {open && <EditorDialog {...props} apply={patch => { props.apply(patch); setOpen(false); }} />}
  </Dialog.Root>;
}

interface Controls {
  recipe: Recipe;
  context: Context;
  change: (recipe: Recipe) => void;
}

function PinButton({ field, recipe, change }: Controls & { field: Field }) {
  const pinned = recipe.pins.includes(field);
  return <button className="icon prompt-pin" aria-label={names[field] + " 조합 고정"} aria-pressed={pinned}
    title={pinned ? "조합 고정 해제" : "장르 변경과 새 조합에서 유지"}
    onClick={() => change({ ...recipe, pins: pinned
      ? recipe.pins.filter(key => key !== field) : [...recipe.pins, field] })}>
    <Pin />
  </button>;
}

function Picker({ field, ...controls }: Controls & { field: Exclude<Field, "palette"> }) {
  const { recipe, context, change } = controls;
  const { picks } = recipe;
  const reserved = context.reserved[field];
  const fixed = context.projectFields[field];
  const isFeature = field === context.feature;
  const generated = recipe.idea?.fields[field];
  return <div className={isFeature ? "prompt-feature" : "prompt-field"}>
    <div className="row">
      <label htmlFor={"pick-" + field}>{isFeature && <Sparkles />}{names[field]}</label>
      {isFeature && <button className="text-link" onClick={() => change({ ...recipe,
        picks: { ...picks, [field]: nextPick(field, picks[field]) } })}>
        <Dices />다른 아이디어
      </button>}
    </div>
    {reserved ? <div className="prompt-reserved" title={fixed}><LockKeyhole />
      <span>{fixed ? "프로젝트 · " + fixed : "작업실 설정 사용"}</span>
    </div> :
      <div className="prompt-option">
        <select id={"pick-" + field} value={picks[field]} title={picks[field] === MODEL_PICK ? generated?.label : undefined} onChange={e => {
          const value = Number(e.target.value);
          change(field === "genre" ? remix(recipe, context, value)
            : { ...recipe, picks: { ...picks, [field]: value } });
        }}>
          {field !== "genre" && !context.reference && <option value={-1}>지정 안 함</option>}
          {generated && <option value={MODEL_PICK}>✦ {generated.label}</option>}
          {choices[field].map(([label], i) => <option key={label} value={i}>{label}</option>)}
        </select>
        <ChevronDown aria-hidden />
        {field !== "genre" && !context.reference && <PinButton {...controls} field={field} />}
      </div>}
  </div>;
}

function PalettePicker(controls: Controls) {
  const { recipe, context, change } = controls;
  const current = recipe.picks.palette;
  const generated = recipe.idea?.fields.palette;
  const pick = (palette: number) => change({ ...recipe, picks: { ...recipe.picks, palette } });
  return <div className="prompt-palette" role="group" aria-label="색상 팔레트">
    <div className="row">
      <strong>색상 팔레트</strong>
      {context.reserved.palette ? <small title={context.projectFields.palette}>
        {context.projectFields.palette ? "프로젝트 · " + context.projectFields.palette : "작업실 설정 사용"}
      </small> : <div className="flex">
        {generated && <button className="text-link" aria-pressed={current === MODEL_PICK}
          title={generated.text} onClick={() => pick(MODEL_PICK)}><Sparkles />{generated.label}</button>}
        {current !== MODEL_PICK && <small>{palettes[current]?.[0] ?? "지정 안 함"}</small>}
        {!context.reference && <PinButton {...controls} field="palette" />}
      </div>}
    </div>
    {!context.reserved.palette && <div className="swatches">
      {!context.reference && <button aria-label="색상 지정 안 함" title="색상 지정 안 함"
        aria-pressed={current === -1} onClick={() => pick(-1)}><Ban /></button>}
      {palettes.map(([name, dark, mid, accent], i) =>
        <button key={name} aria-label={name} title={name} aria-pressed={i === current} onClick={() => pick(i)}>
          <span style={{ backgroundColor: dark }} /><span style={{ backgroundColor: mid }} />
          <span style={{ backgroundColor: accent }} />
        </button>)}
    </div>}
  </div>;
}

function DesignControls(controls: Controls) {
  const { recipe, context, change } = controls;
  const { levels } = recipe;
  const canShuffle = context.available.some(key => !recipe.pins.includes(key));
  return <>
    <div className="prompt-group">
      <div className="row">
        <h3>게임 콘셉트</h3>
        <button className="outline remix" disabled={!canShuffle} onClick={() => change(remix(recipe, context))}>
          <Shuffle />새 조합
        </button>
      </div>
      <p>{Object.values(context.projectFields).some(Boolean)
        ? "프로젝트에서 정한 항목은 장르를 바꾸거나 새로 조합해도 유지됩니다."
        : "장르를 바꾸면 어울리는 설정을 추천합니다. 유지할 항목은 핀으로 고정하세요."}</p>
      <div className="prompt-grid">
        <Picker {...controls} field="genre" />
        <Picker {...controls} field="style" />
        {context.fields.map(key => <Picker key={key} {...controls} field={key} />)}
      </div>
      <PalettePicker {...controls} />
    </div>
    {context.character && <div className="prompt-group">
      <div className="row"><h3>능력치</h3><small>0은 생략 · 1~3은 표현 강도</small></div>
      <div className="prompt-grid">
        {context.activeStats.map(key => {
          const level = levels[key];
          const [label] = abilities[key];
          const detail = level ? abilities[key][level][0] : "생략";
          return <label className="prompt-stat" key={key}>
            <span className="row"><span>{label} <b>{level}</b></span><small>{detail}</small></span>
            <input type="range" min={0} max={3} value={level} aria-label={label} aria-valuetext={level + " · " + detail}
              onChange={e => change({ ...recipe, levels: { ...levels, [key]: Number(e.target.value) } })} />
          </label>;
        })}
      </div>
      {context.activeStats.length < 4 && <p>고정한 외형이나 의상·장비와 겹치는 능력치는 생략합니다.</p>}
    </div>}
  </>;
}

function ReferenceControls(controls: Controls) {
  const { recipe, context, change } = controls;
  const { targets, portrait, character } = context;
  const target = targets.includes(recipe.target) ? recipe.target : targets[0] ?? "keep";
  return <div className="prompt-group">
    <h3>참조 이미지 편집</h3>
    <p>{targets.length === 1 && target === "outfit" ? "기준본의 인물과 자세를 유지하고 새 의상을 선택합니다."
      : context.expression ? "표정은 작업실에서 고르세요. 추가 요청에는 눈매와 입 모양 등 원하는 변화를 적으세요."
      : portrait ? "초상화와 표정은 얼굴의 특징을 유지합니다. 표정은 작업실에서 선택하세요."
      : "바꿀 항목 하나를 선택하세요. 프로젝트와 작업실에서 고정한 항목은 유지됩니다."}</p>
    <div className="choices" role="group" aria-label="변경할 항목">
      {targets.map(key => <button className="chip" key={key} aria-pressed={target === key}
        onClick={() => change({ ...recipe, target: key,
          picks: key === "keep" || recipe.picks[key] !== -1 ? recipe.picks
            : { ...recipe.picks, [key]: Math.max(0, recipe.picks.genre) },
        })}>{key === target && <Check />}{key === "keep" ? "원본 유지" : names[key]}</button>)}
    </div>
    {target === "keep" ? <p className="prompt-preserve"><LockKeyhole />
      {context.expression ? "얼굴 안쪽만 편집해 선택한 전신의 의상과 포즈를 유지합니다."
        : character ? context.reserved.style ? "인물의 특징을 유지하고 프로젝트 화풍을 적용합니다."
        : "캐릭터의 인상과 그림체를 유지하고 선택한 시점·표정을 적용합니다."
        : "카메라와 지형, 이동 경로를 유지하고 선택한 시간대·날씨를 적용합니다."}
    </p> : target === "palette" ? <PalettePicker {...controls} /> : <Picker {...controls} field={target} />}
  </div>;
}

function PromptPreview({ proposal, previous, replace }: {
  proposal: ReturnType<typeof propose>; previous?: Recipe; replace: boolean;
}) {
  const { description, note, before, after, context, patch } = proposal;
  const { picks, levels, target } = patch.promptSession.recipe;
  const prior = previous && compose(previous, context).description;
  const display = useRef<HTMLParagraphElement>(null);
  // Keep the changed sentence visible even after a long handwritten prefix.
  useEffect(() => {
    const box = display.current;
    const rect = (box?.querySelector("mark") ?? box?.querySelector("span"))?.getBoundingClientRect();
    if (!box || !rect) return;
    const top = rect.top - box.getBoundingClientRect().top;
    if (top < 0 || top + rect.height > box.clientHeight) box.scrollTop += top - 12;
  }, [picks, levels, target, replace]);
  return <p ref={display} className="prompt-text" tabIndex={0} lang="en">
    {!replace && before}
    <span>{description.map((sentence, i) =>
      <span key={i}>{i > 0 && " "}{prior && !prior.includes(sentence) ? <mark>{sentence}</mark> : sentence}</span>
    )}{note && "\n" + note}</span>
    {!replace && after}
  </p>;
}

function EditorDialog({ draft, genre, projectId, style, apply }: EditorProps) {
  const [recipe, setRecipe] = useState<Recipe>(() => {
    const start = draft.promptSession?.recipe ?? initialRecipe(genre, draft.kind);
    if (!draft.identity) return start;
    return { ...start, target: draft.identity.mode === "outfit" ? "outfit" : "keep",
      picks: { ...start.picks, outfit: start.picks.outfit === -1 ? 0 : start.picks.outfit } };
  });
  const [ideas, setIdeas] = useState(false);
  const [previous, setPrevious] = useState<Recipe>();
  const [replace, setReplace] = useState(false);
  const proposal = propose(draft, recipe, replace, style);
  const { context, patch, before, after, updating } = proposal;
  const controls = { recipe, context, change: (next: Recipe) => { setPrevious(recipe); setRecipe(next); } };
  const selected = recipe.picks.genre === MODEL_PICK ? recipe.idea : undefined;
  const hasOriginal = !!(before + after).trim();
  const length = promptLength(patch.prompt, draft.views);
  const warning = styleWarning(patch.prompt, style);
  const palette = palettes[recipe.picks.palette];
  const theme = !context.reserved.palette && palette ? {
    "--ink": palette[1], "--tone": palette[2], "--glint": palette[3],
  } as CSSProperties : undefined;
  return <Dialog.Portal>
    <Dialog.Overlay className="scrim" />
    <Dialog.Content className="panel prompt-editor" aria-describedby={undefined}>
      <header className="row">
        <div className="flex">
          <span className="prompt-mark"><WandSparkles /></span>
          <Dialog.Title>프롬프트 자동 편집기</Dialog.Title>
          <span className="tag">{kinds[draft.kind]}{context.reference && " · 참조 편집"}</span>
        </div>
        {!context.reference && <div className="segmented prompt-mode" role="group" aria-label="편집 방식">
          <button aria-pressed={!ideas} onClick={() => setIdeas(false)}>직접 조합</button>
          <button aria-pressed={ideas} onClick={() => setIdeas(true)}><Cpu />로컬 LLM</button>
        </div>}
        <div className="flex">
          <button className="text-link" disabled={!previous} title="직전에 변경한 설정 되돌리기" onClick={() => {
            if (previous) setRecipe({ ...previous, note: recipe.note });
            setPrevious(undefined);
          }}><RotateCcw />되돌리기</button>
          <Dialog.Close className="icon" aria-label="닫기"><X /></Dialog.Close>
        </div>
      </header>
      <div className="prompt-body">
        <div className="prompt-controls" hidden={ideas}>
          {context.reference ? <ReferenceControls {...controls} /> : <DesignControls {...controls} />}
        </div>
        {!context.reference && <div className="prompt-controls" hidden={!ideas}>
          <IdeaPanel active={ideas} projectId={projectId} draft={draft} genre={genre} {...controls} />
        </div>}
        <div className="prompt-output">
          {ideas ? <div className="idea-selected">
            <strong className="flex"><Sparkles />{selected?.title ?? "현재 조합"}</strong>
            <p>{selected ? [selected.genre, ideaModelName(selected.modelId)].join(" · ")
              : "현재 직접 조합한 문장입니다. 새 후보를 선택하면 미리보기가 바뀝니다."}</p>
          </div> : !context.reference && <div style={theme}>
            <Picker {...controls} field={context.feature} />
          </div>}
          <label>추가 문구 <small>선택 사항 · 입력한 그대로 반영</small>
            <input value={recipe.note} placeholder={context.character
              ? "예) Three tiny bells hang from the collar." : "예) A trail of petals leads to the gate."}
              onChange={e => setRecipe({ ...recipe, note: e.target.value })} />
          </label>
          <div className="prompt-result">
            <div className="row">
              <h3 className="flex"><Feather />프롬프트 미리보기</h3>
              <small className={length > 4000 ? "danger" : ""}>{length.toLocaleString()} / 4,000</small>
            </div>
            {hasOriginal && <div className="segmented" role="group" aria-label="기존 문구 처리">
              <button aria-pressed={!replace} onClick={() => setReplace(false)}>
                {updating ? "자동 문구만 수정" : "기존 문구에 추가"}
              </button>
              <button aria-pressed={replace} onClick={() => setReplace(true)}>전체 교체</button>
            </div>}
            {replace && <p className="warn">적용하면 기존 문구와 트렌드 선택을 지웁니다.</p>}
            <PromptPreview proposal={proposal} previous={previous} replace={replace} />
          </div>
          {length > 4000 ? <p className="danger" role="alert">변형 문구를 포함해 4,000자 이하로 줄여 주세요.</p>
            : warning ? <p className="warn" role="status">{warning}</p>
            : <p>{style && Object.values(style).some(value => typeof value === "string" && value.trim()) && `스타일 v${draft.version} 자동 적용 · `}
              최종 문구와 글자 수는 작업실의 조합 미리보기에서 확인하세요.</p>}
        </div>
      </div>
      <footer className="row">
        <p>적용한 프롬프트는 작업실에서 직접 수정할 수 있습니다.</p>
        <div className="flex">
          <Dialog.Close className="outline">취소</Dialog.Close>
          <button className="primary" disabled={length > 4000 || (ideas && !selected)} onClick={() => apply(patch)}>
            <Check />프롬프트 적용
          </button>
        </div>
      </footer>
    </Dialog.Content>
  </Dialog.Portal>;
}
