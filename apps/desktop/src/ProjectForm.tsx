import { useState } from "react";
import { ArrowRight, History, Layers3, Plus, Save, Settings2, X } from "lucide-react";
import * as Dialog from "@radix-ui/react-dialog";
import { api, type Project, type ProjectInput, type Style } from "./api";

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
          <dl>{fields.map(([key, name]) => <div key={key}><dt>{name}</dt><dd>{item.style[key] || "미입력"}</dd></div>)}</dl>
          {copy && <Dialog.Close asChild><button className="primary" onClick={() => copy(item)}>스타일 v{selected}을 편집창에 복사</button></Dialog.Close>}
        </>}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

export function ProjectForm({ project, busy, onSave, onCancel }: {
  project?: Project;
  busy: boolean;
  onSave: (input: ProjectInput) => void;
  onCancel?: () => void;
}) {
  const [data, set] = useState<ProjectInput>(() => project
    ? { name: project.name, genre: project.genre, aspect: project.aspect, style: { ...project.style } }
    : { name: "", genre: "", aspect: "16:9", style: { palette: "", line: "", detail: "", lighting: "", exclusions: "" } });
  return <form className="project-form" onSubmit={e => {
    e.preventDefault();
    if (!busy && data.name.trim()) onSave({ ...data, name: data.name.trim() });
  }}>
    <header className="flex">
      <h2>{project ? "프로젝트 설정" : "새 프로젝트"}</h2>
      {project && <span className="tag accent">스타일 v{project.version}</span>}
      {project && <StyleHistory projectId={project.id} version={project.version}
        copy={item => set({ ...data, style: { ...item.style } })} />}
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
      <p>작업실에서 프롬프트에 추가할 수 있습니다. 영문 입력을 권장합니다.</p>
    </div>
    <div className="form-grid">
      {fields.map(([key, label, example]) =>
        <label key={key} className={key === "palette" ? "span" : undefined}>{label}
          <input value={data.style[key]} placeholder={example} maxLength={1000}
            onChange={e => set({ ...data, style: { ...data.style, [key]: e.target.value } })} />
        </label>)}
    </div>
    {project && <p>기존 작업과 확정 문구는 그대로 두고 새 스타일 버전을 만듭니다.</p>}
    <footer className="flex">
      {onCancel && <button type="button" className="outline" onClick={onCancel} disabled={busy}>취소</button>}
      <button className="primary stretch" disabled={!data.name.trim() || busy}>
        {project ? <><Save />스타일 v{project.version + 1} 저장</> : <><Plus />프로젝트 만들기 <ArrowRight /></>}
      </button>
    </footer>
  </form>;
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
