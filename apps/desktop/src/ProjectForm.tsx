import { useState } from "react";
import { ArrowRight, History, Layers3, Plus, Save, Settings2, X } from "lucide-react";
import * as Dialog from "@radix-ui/react-dialog";
import { api, type Project, type ProjectInput, type Style } from "./api";
import { ReferencePicker, StyleReference, useReferences } from "./ReferencePicker";
import { useImage } from "./useImage";
import { choices } from "./prompt/catalog";
import { techniqueName } from "./prompt/compose";

export function Brand() {
  return <div className="brand"><span><Layers3 size={21} strokeWidth={2.35} /></span>GameArt <b>Studio</b></div>;
}

const fields: [keyof Style, string, string][] = [
  ["palette", "색상 팔레트", "예) moss green, pale gold, midnight blue"],
  ["line", "선 굵기", "예) fine outlines"],
  ["detail", "묘사 밀도", "예) simplified forms"],
  ["lighting", "광원", "예) soft rim light"],
  ["exclusions", "제외 요소", "예) text, logos, watermarks"],
];

function HistoryReference({ projectId, version, id }: { projectId: string; version: number; id: string }) {
  const { items } = useReferences(projectId);
  const image = useImage(projectId, id, "reference");
  return <StyleReference id={id} image={image} version={version} reference={items.find(r => r.id === id)} />;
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
          {item.style.styleReferenceId && <HistoryReference projectId={projectId} version={item.version} id={item.style.styleReferenceId} />}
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

export function ProjectForm({ project, busy, onSave, onCancel, initialStyleId }: {
  project?: Project;
  initialStyleId?: string;
  busy: boolean;
  onSave: (input: ProjectInput) => void;
  onCancel?: () => void;
}) {
  const [data, set] = useState<ProjectInput>(() => project
    ? { name: project.name, genre: project.genre, aspect: project.aspect, style: {
        ...project.style, ...(initialStyleId && { styleReferenceId: initialStyleId }),
      } }
    : { name: "", genre: "", aspect: "16:9", style: { palette: "", line: "", detail: "", lighting: "", exclusions: "" } });
  const [custom, setCustom] = useState(() => isCustom(project?.style.technique));
  const [file, pick] = useState<File>();
  const image = useImage(project?.id ?? "", data.style.styleReferenceId, "reference");
  const technique = data.style.technique ?? "";
  const valid = data.name.trim() && (!custom || technique.trim()) && !file && (!data.style.styleReferenceId || image.src);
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
      {initialStyleId && initialStyleId === data.style.styleReferenceId &&
        <p className="accent" role="status">채택한 그림을 아래 기준 화풍 이미지로 선택했습니다. 적용하려면 새 스타일 버전을 저장하세요.</p>}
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
      <ReferencePicker forStyle projectId={project.id} selected={data.style.styleReferenceId} image={image} file={file} pick={pick}
        onSelect={ref => set({ ...data, style: { ...data.style, styleReferenceId: ref?.id } })} />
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
