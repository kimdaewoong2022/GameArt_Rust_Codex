import { useState } from "react";
import { ArrowRight, ArrowRightLeft, History, Layers3, Plus, Save, Settings2, X } from "lucide-react";
import * as Dialog from "@radix-ui/react-dialog";
import { api, type Kind, type Project, type ProjectInput, type Style } from "./api";
import { ReferencePicker, StyleReferences, useReferences, useStyleImages } from "./ReferencePicker";
import { type TextField } from "./plan";
import { choices } from "./prompt/catalog";
import { techniqueName } from "./prompt/compose";

export function Brand() {
  return <div className="brand"><span><Layers3 size={21} strokeWidth={2.35} /></span>GameArt <b>Studio</b></div>;
}

const fields: [TextField, string, string][] = [
  ["palette", "색상 팔레트", "예) moss green, pale gold, midnight blue"],
  ["line", "선 굵기", "예) fine outlines"],
  ["detail", "묘사 밀도", "예) simplified forms"],
  ["lighting", "광원", "예) soft rim light"],
  ["exclusions", "제외 요소", "예) text, logos, watermarks"],
];

function HistoryReference({ projectId, version, style }: { projectId: string; version: number; style: Style }) {
  const { items } = useReferences(projectId);
  const images = useStyleImages(projectId, style);
  return <StyleReferences items={items} images={images} version={version} style={style} />;
}

export function StyleHistory({ projectId, version, copy }: {
  projectId: string; version: number; copy?: (project: Project) => void;
}) {
  const [history, setHistory] = useState<Project[]>([]);
  const [selected, setSelected] = useState(version);
  const [error, setError] = useState("");
  const item = history.find(entry => entry.version === selected);
  return <Dialog.Root onOpenChange={open => {
    if (!open) return;
    setSelected(version); setError(""); setHistory([]);
    api.history(projectId).then(setHistory).catch(e => setError(String(e)));
  }}>
    <Dialog.Trigger asChild><button type="button" className="text-link"><History />스타일 이력</button></Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="scrim" />
      <Dialog.Content className="panel stack action-dialog" aria-describedby={undefined}>
        <header className="row">
          <Dialog.Title>스타일 이력</Dialog.Title>
          <Dialog.Close className="icon" aria-label="닫기"><X /></Dialog.Close>
        </header>
        {error ? <p className="danger">{error}</p> : !history.length ? <p>이력을 불러오는 중입니다.</p> :
          <label>조회 버전<select value={selected} onChange={e => setSelected(Number(e.target.value))}>
            {history.map((p, i) => <option key={p.version} value={p.version}>v{p.version} · {p.name}{i === 0 ? " (최신)" : ""}</option>)}
          </select></label>}
        {item && <>
          <p>{[item.genre, item.aspect].filter(Boolean).join(" · ")}</p>
          {item.style.styleReferenceId && <HistoryReference projectId={projectId} version={item.version} style={item.style} />}
          <dl>
            <div><dt>공통 화풍</dt><dd>{techniqueName(item.style.technique) || "지정 안 함"}</dd></div>
            {fields.map(([key, name]) => <div key={key}><dt>{name}</dt><dd>{item.style[key] || "미입력"}</dd></div>)}
          </dl>
          {copy && <Dialog.Close asChild><button className="primary" onClick={() => copy(item)}>스타일 v{selected}을 편집창에 복사</button></Dialog.Close>}
        </>}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

export interface StyleSelection { id: string; role: Kind | "single" }

function withSelection(style: Style, selection?: StyleSelection): Style {
  if (!selection) return { ...style };
  const pair = selection.role !== "single" && style.styleReferenceId;
  if (!pair) return { ...style, styleReferenceId: selection.id };
  // Keep an existing pair's saved input mode, even for versions that predate swatches.
  return {
    ...style,
    styleReferenceId: selection.role === "character" ? selection.id : style.styleReferenceId,
    secondaryStyleReferenceId: selection.role === "background" ? selection.id : style.secondaryStyleReferenceId ?? style.styleReferenceId,
    useStyleSwatches: style.secondaryStyleReferenceId ? style.useStyleSwatches : true,
  };
}

function PaletteCorrection({ strength = 0, change }: { strength?: number; change: (value?: number) => void }) {
  return <section className="palette-control">
    <div className="row">
      <label className="flex">
        <input id="palette-correction" type="checkbox" checked={strength > 0}
          onChange={e => change(e.target.checked ? 60 : undefined)} />색상 팔레트 보정
      </label>
      {strength > 0 && <div className="flex">
        <label htmlFor="palette-strength">강도</label>
        <input id="palette-strength" type="range" min="1" max="100" value={strength}
          aria-valuetext={`${strength}%`} onChange={e => change(e.target.valueAsNumber)} />
        <output htmlFor="palette-strength">{strength}%</output>
      </div>}
    </div>
    <p>생성 후 화풍 이미지 원본 전체에서 추출한 색으로 보정합니다. 밝기를 최대한 유지하고 합성 보호 영역은 그대로 둡니다.</p>
  </section>;
}

export function ProjectForm({ project, busy, onSave, onCancel, initialStyle }: {
  project?: Project;
  initialStyle?: StyleSelection;
  busy: boolean;
  onSave: (input: ProjectInput) => void;
  onCancel?: () => void;
}) {
  const [data, set] = useState<ProjectInput>(() => project
    ? { name: project.name, genre: project.genre, aspect: project.aspect, style: withSelection(project.style, initialStyle) }
    : { name: "", genre: "", aspect: "16:9", style: { palette: "", line: "", detail: "", lighting: "", exclusions: "" } });
  const [custom, setCustom] = useState(() => isCustom(project?.style.technique));
  const [file, pick] = useState<File>();
  const [secondFile, pickSecond] = useState<File>();
  const library = useReferences(project?.id);
  const images = useStyleImages(project?.id ?? "", data.style);
  const { styleReferenceId: first, secondaryStyleReferenceId: second } = data.style;
  const firstHash = library.items.find(item => item.id === first)?.sha256;
  const duplicate = !!second && (second === first || (!!firstHash && library.items.find(item => item.id === second)?.sha256 === firstHash));
  const setStyle = (values: Partial<Style>) => set(current => ({ ...current, style: { ...current.style, ...values } }));
  const clearFirst = () => setStyle({ styleReferenceId: second, secondaryStyleReferenceId: undefined, useStyleSwatches: undefined,
    paletteStrength: second ? data.style.paletteStrength : undefined });
  const selectSecond = (id?: string) => setStyle({
    secondaryStyleReferenceId: id, useStyleSwatches: !id ? undefined : second ? data.style.useStyleSwatches : true,
  });
  const technique = data.style.technique ?? "";
  const valid = data.name.trim() && (!custom || technique.trim()) && !file && !secondFile && images.ready && !duplicate;
  return <form className="project-form" onSubmit={e => {
    e.preventDefault();
    if (!busy && valid) onSave({ ...data, name: data.name.trim() });
  }}>
    <header className="flex">
      <h2>{project ? "프로젝트 설정" : "새 프로젝트"}</h2>
      {project && <span className="tag accent">스타일 v{project.version}</span>}
      {project && <StyleHistory projectId={project.id} version={project.version}
        copy={item => {
          setCustom(isCustom(item.style.technique));
          set({ ...data, style: { ...item.style } });
        }} />}
    </header>
    <div className="form-grid">
      <label className="span">프로젝트 이름 <input required autoFocus={!project} value={data.name}
        maxLength={1000} onChange={e => set({ ...data, name: e.target.value })} placeholder="예) 씨앗 등대지기" /></label>
      <label>게임 장르<input value={data.genre} maxLength={1000} onChange={e => set({ ...data, genre: e.target.value })}
        placeholder="예) 어드벤처 RPG" /></label>
      <label>게임 화면비<input value={data.aspect} maxLength={1000} onChange={e => set({ ...data, aspect: e.target.value })} /></label>
    </div>
    <div className="style-title">
      <h3>아트 스타일 <small>선택 사항</small></h3>
      <p>저장한 항목을 새 캐릭터와 배경에 자동 적용합니다.</p>
      {initialStyle && initialStyle.id === (initialStyle.role === "background" ? second : first) &&
        <p className="accent" role="status">채택한 그림을 {initialStyle.role === "background" ? "배경" : second ? "캐릭터" : "기준"} 화풍 이미지로 선택했습니다. 적용하려면 새 스타일 버전을 저장하세요.</p>}
    </div>
    <div className="form-grid">
      <label>공통 화풍
        <select value={custom ? "custom" : technique} onChange={e => {
          const value = e.target.value;
          setCustom(value === "custom");
          set({ ...data, style: { ...data.style, technique: value === "custom" ? "" : value } });
        }}>
          <option value="">지정 안 함</option>
          {choices.style.map(([name, text]) => <option key={name} value={text}>{name}</option>)}
          <option value="custom">직접 입력</option>
        </select>
      </label>
      {custom && <label>화풍 설명
        <input required maxLength={1000} value={technique} placeholder="예) colored pencil on textured paper"
          onChange={e => set({ ...data, style: { ...data.style, technique: e.target.value } })} />
      </label>}
      {fields.map(([key, label, example]) =>
        <label key={key} className={custom && key === "palette" ? "span" : undefined}>{label}
          <input value={data.style[key] ?? ""} placeholder={example} maxLength={1000}
            onChange={e => set({ ...data, style: { ...data.style, [key]: e.target.value } })} />
        </label>)}
    </div>
    {project ? <>
      <div className="style-pickers">
        <ReferencePicker forStyle="primary" projectId={project.id} library={library} selected={first} otherId={second}
          image={images.primary} file={file} pick={pick} onSelect={ref => ref ? setStyle({ styleReferenceId: ref.id }) : clearFirst()} />
        {first && <ReferencePicker forStyle="secondary" projectId={project.id} library={library} selected={second} otherId={first}
          image={images.secondary} file={secondFile} pick={pickSecond} onSelect={ref => selectSecond(ref?.id)} />}
      </div>
      {duplicate && <p className="danger" role="alert">캐릭터와 배경 화풍에 서로 다른 그림을 골라 주세요.</p>}
      {first && <>
        <div className="row style-pair-note">
          <p>{second ? "두 그림을 캐릭터와 배경에 함께 적용합니다. 한 장을 해제하면 남은 그림만 씁니다."
            : "선택한 그림을 공통 기준으로 씁니다. 두 장을 쓸 때는 첫 칸에 캐릭터, 다음 칸에 배경을 넣으세요."}</p>
          {second && !duplicate && <button type="button" className="text-link"
            onClick={() => setStyle({ styleReferenceId: second, secondaryStyleReferenceId: first })}>
            <ArrowRightLeft />역할 바꾸기
          </button>}
        </div>
        {second && <section className="palette-control">
          <label className="flex">
            <input id="use-style-swatches" type="checkbox" checked={!!data.style.useStyleSwatches}
              onChange={e => setStyle({ useStyleSwatches: e.target.checked })} />그림의 일부만 참조
          </label>
          <p>두 그림에서 작은 조각을 뽑아 포즈나 구도가 그대로 따라오는 현상을 줄입니다. 해제하면 그림 전체를 참고합니다.</p>
        </section>}
        <PaletteCorrection strength={data.style.paletteStrength} change={paletteStrength => setStyle({ paletteStrength })} />
      </>}
      <p>저장하면 새 작업에 스타일 v{project.version + 1}을 적용합니다. 기존 작업과 확정 문구는 그대로 유지됩니다.</p>
    </> : <p>기준 화풍 이미지는 프로젝트를 만든 뒤 프로젝트 설정에서 추가할 수 있습니다.</p>}
    <footer className="flex">
      {onCancel && <button type="button" className="outline" onClick={onCancel} disabled={busy}>취소</button>}
      <button className="primary stretch" disabled={!valid || busy}>
        {project ? <><Save />스타일 v{project.version + 1} 저장</> : <><Plus />프로젝트 만들기 <ArrowRight /></>}
      </button>
    </footer>
  </form>;
}

function isCustom(value?: string) {
  return !!value && !choices.style.some(([, text]) => text === value);
}

export function Welcome({ settings, backups, onSave, busy }: {
  settings: () => void; backups: () => void; onSave: (input: ProjectInput) => void; busy: boolean;
}) {
  return <main className="welcome">
    <div className="welcome-box">
      <section className="cover">
        <Brand />
        <div className="intro">
          <div className="eyebrow">FLUX.2 KLEIN · 4B</div>
          <h1>게임의 첫 장면을<br />그려 보세요.</h1>
          <p>캐릭터와 배경의 스타일을 정하고<br />한 번에 여러 시안을 만들 수 있어요.</p>
        </div>
        <div className="flex welcome-links">
          <button className="cover-link" onClick={settings}><Settings2 />환경 점검</button>
          <button className="cover-link" onClick={backups}>백업 복원<ArrowRight /></button>
        </div>
      </section>
      <ProjectForm busy={busy} onSave={onSave} />
    </div>
  </main>;
}
