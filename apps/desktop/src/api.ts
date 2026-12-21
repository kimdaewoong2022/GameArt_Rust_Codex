import { invoke } from "@tauri-apps/api/core";

export interface Style {
  palette: string;
  line: string;
  detail: string;
  lighting: string;
  exclusions: string;
}
export interface ProjectInput {
  name: string;
  genre: string;
  aspect: string;
  style: Style;
}
export interface Project extends ProjectInput {
  id: string;
  version: number;
}
export type Mode = "simulation" | "real";
export type Kind = "character" | "background";
export interface Reference {
  id: string;
  name: string;
  sha256: string;
  width: number;
  height: number;
}
export interface Batch {
  batchId: string;
  version: number;
  kind: Kind;
  prompt: string;
  width: number;
  height: number;
  views: string[];
  seeds: string[];
  excluded: number[];
  mode: Mode;
  trendIds?: string[];
  referenceId?: string | null;
}
export interface TrendInput {
  url: string;
  publishedAt: string | null;
  summary: string;
  features: string;
  usage: string;
  evidence: string;
}
export interface Trend extends TrendInput { id: string; collectedAt: number }
export interface Brief {
  modelId: string;
  brief: string;
  locked: string;
  changes: string;
  trendIds: string[];
}
export interface Plan {
  summaryKo: string;
  promptEn: string;
  trendIds: string[];
  conflicts: string[];
}
export interface Combo {
  index: number;
  view: string;
  seed: string;
  prompt: string;
  selected: boolean;
}
interface Output {
  sha256: string;
  width: number;
  height: number;
  modelHash: string;
  graphHash: string;
  serverVersion: string;
  elapsedMs: number;
}
export interface Job extends Omit<Batch, "views" | "seeds" | "excluded"> {
  id: string;
  view: string;
  seed: string;
  state: string;
  sequence: number;
  attempt: number;
  error: string | null;
  createdAt: number;
  output: Output | null;
}
export interface Snapshot {
  project: Project;
  paused: boolean;
  jobs: Job[];
}
export interface Settings {
  modelDir: string;
  comfyPort: number;
  lmPort: number;
}
export interface Diagnosis {
  settings: Settings;
  checks: { name: string; status: "ok" | "warning" | "error"; detail: string }[];
  ready: boolean;
  editReady: boolean;
  status: "READY" | "MODEL_ONLY" | "BLOCKED";
}
export interface ReviewInput {
  status: "approved" | "revision" | "rejected";
  checklist: string[];
  notes: string;
  actor: string;
}
export interface Review extends ReviewInput { createdAt: number }
export interface ExportInput {
  name: string;
  actor: string;
  evidence: string;
  rightsConfirmed: boolean;
}

// Only the user-selected file contents cross the boundary on import. Rust owns project paths.
export const api = {
  projects: () => invoke<Project[]>("projects"),
  create: (input: ProjectInput) => invoke<Project>("create_project", { input }),
  save: (projectId: string, input: ProjectInput) => invoke<Project>("save_project", { projectId, input }),
  settings: () => invoke<Settings>("settings"),
  diagnose: (settings: Settings) => invoke<Diagnosis>("diagnose", { settings }),
  snapshot: (projectId: string) => invoke<Snapshot>("snapshot", { projectId }),
  trends: (projectId: string) => invoke<Trend[]>("list_trends", { projectId }),
  addTrend: (projectId: string, input: TrendInput) => invoke<Trend[]>("add_trend", { projectId, input }),
  models: () => invoke<string[]>("lm_models"),
  plan: (projectId: string, input: Brief) => invoke<Plan>("plan_prompt", { projectId, ...input }),
  references: (projectId: string) => invoke<Reference[]>("references", { projectId }),
  importReference: (projectId: string, name: string, base64: string, rightsConfirmed: boolean) =>
    invoke<Reference>("import_reference", { projectId, name, base64, rightsConfirmed }),
  referenceImage: (projectId: string, referenceId: string) =>
    invoke<string>("reference_image", { projectId, referenceId }),
  preview: (projectId: string, batch: Batch) => invoke<Combo[]>("preview_batch", { projectId, batch }),
  enqueue: (projectId: string, batch: Batch) => invoke<Snapshot>("enqueue_batch", { projectId, batch }),
  pause: (projectId: string, paused: boolean) => invoke<Snapshot>("pause_queue", { projectId, paused }),
  cancel: (projectId: string, jobId: string) => invoke<Snapshot>("cancel_job", { projectId, jobId }),
  retry: (projectId: string, jobId: string) => invoke<Snapshot>("retry_job", { projectId, jobId }),
  image: (projectId: string, jobId: string) => invoke<string>("image_data", { projectId, jobId }),
  reviews: (projectId: string, jobId: string) => invoke<Review[]>("reviews", { projectId, jobId }),
  review: (projectId: string, jobId: string, input: ReviewInput) =>
    invoke<Review[]>("review_asset", { projectId, jobId, input }),
  export: (projectId: string, jobId: string, input: ExportInput) =>
    invoke<string>("export_png", { projectId, jobId, ...input }),
};
