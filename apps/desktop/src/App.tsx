import { useEffect, useRef, useState } from "react";
import {
  AlertCircle, ArrowLeft, Cpu, FolderOpen, GalleryHorizontalEnd, Layers3, ListVideo, LoaderCircle,
  ArchiveRestore, PackageOpen, Palette, Plus, SlidersHorizontal, WandSparkles, X,
} from "lucide-react";
import { api, type Batch, type Diagnosis, type Job, type Project, type ProjectInput, type Settings, type Snapshot, type TrialRequest } from "./api";
import { deriveDraft, editAvailable, memoryDraft, newDraft, pending, reuseDraft, successful, type Draft } from "./plan";
import { Welcome, Brand, ProjectForm, type StyleSelection } from "./ProjectForm";
import { Diagnostics, generationStatus } from "./Diagnostics";
import { Workshop } from "./Workshop";
import { Gallery, Queue } from "./Results";
import { Viewer } from "./Viewer";
import { Backups } from "./Backups";
import { DeliveryPage } from "./Delivery";
import { isTrashed } from "./plan";
import { applyProjectVersion } from "./prompt/compose";

const pages = {
  studio: ["작업실", WandSparkles], queue: ["작업 대기열", ListVideo], gallery: ["이미지 검수", GalleryHorizontalEnd],
  style: ["프로젝트 설정", Palette], settings: ["환경 점검", SlidersHorizontal], create: ["새 프로젝트", Plus],
  delivery: ["게임용 납품", PackageOpen], backups: ["백업·복원", ArchiveRestore],
} as const;
type Page = keyof typeof pages;
const nav = ["studio", "queue", "gallery", "delivery", "style", "backups", "settings"] as const;

function Sidebar({ projects, snapshot, diagnostic, running, busy, page, navigate, switchTo }: {
  projects: Project[]; snapshot: Snapshot; diagnostic: Diagnosis | null; running: boolean; busy: boolean;
  page: Page; navigate: (page: Page) => void; switchTo: (project: Project) => void;
}) {
  const { project, jobs } = snapshot;
  return <aside className="sidebar">
    <Brand />
    <div className="project-picker">
      <FolderOpen />
      <select disabled={busy} aria-label="프로젝트 전환" value={project.id} onChange={e => {
        const next = projects.find(p => p.id === e.target.value);
        if (next) switchTo(next);
      }}>
        {projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
      </select>
    </div>
    <button className="new-project" onClick={() => navigate("create")} disabled={busy}><Plus />새 프로젝트</button>
    <nav>
      {nav.map(key => {
        const [title, Icon] = pages[key];
        const count = key === "queue" ? jobs.filter(pending).length : key === "gallery" ? jobs.filter(successful).length : 0;
        return <button key={key} aria-current={page === key ? "page" : undefined} disabled={busy}
          onClick={() => navigate(key)}><Icon />{title}{count > 0 && <b>{count}</b>}</button>;
      })}
    </nav>
    <button className="engine" onClick={() => navigate("settings")} disabled={busy}>
      <span className="flex"><Cpu />FLUX.2 Klein 4B</span>
      <small className={running ? "" : diagnostic?.ready && editAvailable(diagnostic, diagnostic.settings.lowMemory) ? "ok" : "warn"}>
        <i />{running ? "환경 확인 중" : generationStatus(diagnostic)}
      </small>
    </button>
  </aside>;
}

export default function App() {
  const [projects, setProjects] = useState<Project[]>();
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [settings, setSettings] = useState<Settings>();
  const [diagnosis, setDiagnosis] = useState<Diagnosis | null>(null);
  const [checking, setChecking] = useState(false);
  const [trial, setTrial] = useState<TrialRequest>();
  const testing = useRef(false);
  const [busy, setBusy] = useState(false);
  const [fileOperation, setFileOperation] = useState(false);
  const [error, setError] = useState("");
  const [pollError, setPollError] = useState("");
  const [page, setPage] = useState<Page>("studio");
  const [draft, setDraft] = useState<Draft>();
  const otherDraft = useRef<Draft | undefined>(undefined);
  const [selected, open] = useState<Job>();
  const [initialStyle, setInitialStyle] = useState<StyleSelection>();
  const viewer = selected && snapshot?.jobs.find(j => j.id === selected.id && isTrashed(j) === isTrashed(selected));
  const [notice, setNotice] = useState("");
  const [revision, setRevision] = useState(0);
  const lock = useRef(false);
  const epoch = useRef(0);
  const project = snapshot?.project;

  useEffect(() => {
    if (selected && !viewer) open(undefined);
  }, [selected, viewer]);
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(""), 3600);
    return () => clearTimeout(timer);
  }, [notice]);

  function navigate(next: Page, style?: StyleSelection) {
    setInitialStyle(style);
    setPage(next); setError(""); setNotice("");
    document.querySelector(".content")?.scrollTo?.(0, 0);
  }

  async function diagnose(data: Settings, saveDefaults = false) {
    if (testing.current) return;
    setChecking(true); setError(""); setDiagnosis(null);
    try {
      const report = await api.diagnose(data, saveDefaults);
      if (saveDefaults && !!settings?.lowMemory !== !!report.settings.lowMemory) {
        const low = !!report.settings.lowMemory;
        setDraft(current => current && memoryDraft(current, low));
        if (otherDraft.current) otherDraft.current = memoryDraft(otherDraft.current, low);
      }
      setDiagnosis(report); setSettings(report.settings);
    } catch (e) { setError(String(e)); } finally { setChecking(false); }
  }

  async function testGeneration(request: TrialRequest) {
    if (testing.current || checking || !diagnosis || request.fingerprint !== diagnosis.fingerprint) return;
    testing.current = true; setTrial(request); setError("");
    try {
      const report = await api.trial(request);
      setDiagnosis(report);
      const result = report.trials?.[0];
      setNotice(result?.success ? "시험 이미지 저장과 디코딩을 확인했습니다." : "환경 점검에서 시험 결과를 확인하세요.");
    } catch (e) {
      // The backend may have invalidated a stale fingerprint during preflight.
      setError(String(e));
      setDiagnosis(null);
      try { setDiagnosis(await api.diagnose(diagnosis.settings)); } catch { /* Leave generation disabled. */ }
    } finally { setTrial(undefined); testing.current = false; }
  }

  async function load(selected: Project, low = !!settings?.lowMemory) {
    const next = await api.snapshot(selected.id);
    open(undefined);
    setSnapshot(next); setDraft(newDraft(next.project, "character", low)); otherDraft.current = undefined;
    try { localStorage.setItem("projectId", selected.id); } catch { /* Optional WebView preference. */ }
    setPollError(""); navigate("studio");
  }

  async function transact(task: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true; ++epoch.current; setBusy(true); setError("");
    try { await task(); } catch (e) { setError(String(e)); }
    finally { lock.current = false; setBusy(false); }
  }

  useEffect(() => {
    if (!("__TAURI_INTERNALS__" in window)) {
      setError("데스크톱 연결이 필요합니다. 프로젝트 폴더에서 npm --prefix apps/desktop run tauri -- dev로 실행하세요.");
      return;
    }
    void transact(async () => {
      const [data, items] = await Promise.all([api.settings(), api.projects()]);
      setSettings(data); void diagnose(data);
      setProjects(items);
      let last: string | null = null;
      try { last = localStorage.getItem("projectId"); } catch { /* Continue with the first project. */ }
      if (items.length) await load(items.find(p => p.id === last) ?? items[0], !!data.lowMemory);
    });
  }, []);

  // A poll started before an action cannot overwrite a newer action result.
  useEffect(() => {
    if (!project) return;
    let fetching = false;
    let active = true;
    const timer = window.setInterval(async () => {
      if (fetching || lock.current) return;
      const request = epoch.current;
      fetching = true;
      try {
        const next = await api.snapshot(project.id);
        if (active && request === epoch.current) { setSnapshot(next); setPollError(""); }
      } catch (e) {
        if (active && request === epoch.current) setPollError(String(e));
      } finally { fetching = false; }
    }, 750);
    return () => { active = false; clearInterval(timer); };
  }, [project?.id]);

  const save = (input: ProjectInput) => transact(async () => {
    if (project && page === "style") {
      const updated = await api.save(project.id, input);
      setProjects(list => list?.map(p => p.id === project.id ? updated : p));
      setSnapshot(current => current && { ...current, project: updated });
      // Old jobs stay on their original version until explicitly upgraded.
      const update = (d: Draft) => d.projectStyle && d.version === project.version
        ? applyProjectVersion(d, project.style, updated) : d;
      if (draft) setDraft(update(draft));
      if (otherDraft.current) otherDraft.current = update(otherDraft.current);
      navigate("studio");
    } else {
      const created = await api.create(input);
      setProjects(list => [created, ...(list ?? [])]);
      await load(created);
    }
  });
  const submit = (batch: Batch) => transact(async () => {
    if (snapshot?.jobs.some(job => isTrashed(job) && (job.id === batch.parentJobId || job.id === batch.revisionOf))) {
      throw "휴지통에 있는 기준본이나 수정 대상은 복원한 뒤 사용할 수 있습니다.";
    }
    const result = await api.enqueue(project!.id, batch);
    setSnapshot(result); setDraft(current => current && { ...current, batchId: crypto.randomUUID() });
    navigate("queue");
  });
  const edit = (next: Draft) => {
    if (draft && draft.kind !== next.kind) otherDraft.current = draft;
    setDraft(next); open(undefined); navigate("studio");
  };
  const reuse = (job: Job) => { if (!isTrashed(job)) edit(reuseDraft(job)); };
  const move = async (job: Job) => {
    if (!project || lock.current) throw new Error("다른 작업을 처리 중입니다. 잠시 후 다시 시도하세요.");
    const restore = isTrashed(job);
    lock.current = true; ++epoch.current; setBusy(true); setNotice("");
    try {
      const next = await (restore ? api.restoreAsset : api.trash)(project.id, job.id);
      const target = next.jobs.find(row => row.id === job.id);
      if (next.project.id !== project.id || !target || isTrashed(target) === restore) {
        throw new Error("변경된 이미지 상태를 확인할 수 없습니다. 목록을 다시 확인하세요.");
      }
      open(undefined); setSnapshot(next); setRevision(value => value + 1); setPollError("");
      setNotice(restore ? "검수 목록으로 복원했습니다." : "이미지를 휴지통으로 옮겼습니다.");
    } finally { lock.current = false; setBusy(false); }
  };
  const restored = (item: Project) => void transact(async () => {
    setProjects(list => [item, ...(list ?? [])]);
    await load(item);
  });
  const refreshReview = () => {
    if (!project) return;
    setRevision(i => i + 1);
    const token = ++epoch.current;
    void api.snapshot(project.id).then(next => {
      if (token === epoch.current) setSnapshot(next);
    }).catch(e => { if (token === epoch.current) setPollError(String(e)); });
  };
  const report = settings ? <Diagnostics saved={settings} diagnosis={diagnosis} busy={checking} run={data => diagnose(data, true)}
    trial={trial} testGeneration={testGeneration} /> :
    <div className="placeholder">설정을 불러오는 중입니다.</div>;
  const held = diagnosis?.checks.filter(c => c.name === "프로젝트 열기 보류") ?? [];
  const repairSettings = diagnosis?.status === "SETTINGS_INVALID";
  const warning = (held.length > 0 || repairSettings) && page !== "settings" &&
    <div className="held-projects warn" role="status">
      {repairSettings && "연결 설정을 읽을 수 없어 실제 생성을 보류했습니다. "}
      {held.length > 0 && <>프로젝트 {held.length}건을 열지 못했습니다. </>}
      <button className="text-link" onClick={() => navigate("settings")}>복구 방법 확인</button>
    </div>;
  const alert = (error || pollError) && <div className="error-box flex" role="alert"><AlertCircle />
    <div>{error || pollError}</div>
    <button className="icon" onClick={() => { setError(""); setPollError(""); }} aria-label="알림 닫기"><X /></button>
  </div>;
  if (!projects || (projects.length > 0 && !snapshot)) return <main className="placeholder boot">
    <Brand />{error ? <><p role="alert">{error}</p><button className="outline" onClick={() => location.reload()}>다시 시도</button></> : <LoaderCircle className="spin" />}
  </main>;
  if (!snapshot || !project || !draft) return <>
    {warning}
    {page === "settings" || page === "backups" ? <main className="content"><div className="inner">
      <button className="outline" disabled={fileOperation} onClick={() => navigate("studio")}><ArrowLeft />프로젝트 만들기로 돌아가기</button>
      {page === "settings" ? report : <Backups restored={restored} operating={setFileOperation} />}
    </div></main> : <Welcome settings={() => navigate("settings")} backups={() => navigate("backups")} busy={busy} onSave={save} />}
    {alert}
  </>;
  const results = { snapshot, open, workshop: () => navigate("studio") };
  return <div className="app">
    <Sidebar projects={projects} snapshot={snapshot} diagnostic={diagnosis} running={checking} busy={busy || fileOperation}
      page={page} navigate={navigate} switchTo={p => void transact(() => load(p))} />
    <main className="content" inert={busy}>
      <div className="inner">
        <header className="row page-title">
          <h1>{pages[page][0]}</h1>
          <div className="flex context"><Layers3 /><span>{project.name}</span><span className="tag">스타일 v{project.version}</span></div>
        </header>
        {warning}
        {page === "studio" && <Workshop key={project.id + draft.kind} project={project} jobs={snapshot.jobs} draft={draft} setDraft={setDraft}
          switchKind={kind => {
            if (kind === draft.kind) return;
            const next = otherDraft.current ?? newDraft(project, kind, !!settings?.lowMemory);
            otherDraft.current = draft; setDraft(next);
          }}
          ready={!!diagnosis?.ready} editReady={editAvailable(diagnosis, draft.lowMemory)} paused={snapshot.paused}
          busy={busy} settings={() => navigate("settings")} onSubmit={submit}
          onAutomatic={(id, seed) => transact(async () => {
            setSnapshot(await api.automatic(project!.id, id, draft.version, seed, !!draft.lowMemory));
            navigate("queue");
          })} />}
        {page === "queue" && <Queue key={project.id} {...results} busy={busy} reuse={reuse} move={move}
          diagnosis={diagnosis} settings={() => navigate("settings")}
          perform={request => void transact(async () => setSnapshot(await request()))} />}
        {page === "gallery" && <Gallery key={project.id} {...results} move={move} />}
        {page === "delivery" && <DeliveryPage key={project.id} snapshot={snapshot} revision={revision} open={open}
          operating={setFileOperation} />}
        {page === "backups" && <Backups snapshot={snapshot} restored={restored} operating={setFileOperation} />}
        {(page === "style" || page === "create") && <div className="panel project-edit">
          <ProjectForm key={page + project.id} project={page === "style" ? project : undefined} initialStyle={initialStyle}
            busy={busy} onSave={save} onCancel={results.workshop} />
        </div>}
        {page === "settings" && report}
      </div>
    </main>
    {alert}
    {notice && !alert && !viewer && <div className="asset-feedback" role="status">{notice}</div>}
    {viewer && <Viewer key={project.id + viewer.id} job={viewer} snapshot={snapshot} move={move} reuse={() => reuse(viewer)}
      selectStyle={style => { open(undefined); navigate("style", style); }}
      derive={(reference, input) => edit(deriveDraft(viewer, reference, snapshot.jobs, input))}
      close={() => open(undefined)} changed={refreshReview} />}
  </div>;
}
