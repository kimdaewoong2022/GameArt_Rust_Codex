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
  parentJobId?: string | null;
  name: string;
  sha256: string;
  width: number;
  height: number;
}
/** Center and radii in thousandths of the square portrait crop. */
export interface FaceMask {
  cx: number;
  cy: number;
  rx: number;
  ry: number;
}
/** Coordinates in thousandths of the original, unflipped reference. */
export interface RearPatch {
  x: number;
  y: number;
  w: number;
  h: number;
}
export interface Batch {
  portraitCrop?: { x: number; y: number; size: number } | null;
  faceMask?: FaceMask;
  mirrorRear?: boolean;
  rearPatches?: RearPatch[];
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
  parentJobId?: string | null;
  revisionOf?: string | null;
  locks?: Record<string, string>;
  scene?: Record<string, string>;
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
  basePrompt?: string;
  cancelRequested?: boolean;
  progress?: { stage: string; done: number; total: number } | null;
  timings?: Record<string, number>;
  reducedFrom?: string | null;
  latestReviewStatus?: ReviewInput["status"] | null;
  quality?: string | null;
  retryOf?: string | null;
  trashedAt?: number | null;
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
  dedicatedComfy?: boolean;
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
export interface RightsInput {
  key: string;
  status: "approved" | "restricted" | "revoked";
  scope: "delivery" | "internal";
  actor: string;
  evidence: string;
  origin: string;
  expiresAt: string | null;
  attribution: string;
}
export interface Decision extends RightsInput { createdAt: number }
export interface Rights {
  sources: { key: string; label: string; history: Decision[] }[];
  blockers: string[];
}
export interface DeliveryItem {
  jobId: string;
  name: string;
  format: "png" | "webp";
  width: number;
  height: number;
  fit: "original" | "pad" | "crop";
  cropConfirmed: boolean;
  pivot: [number, number];
  mask: string | null;
  maskRights?: { origin: string; evidence: string; attribution: string };
  edgeConfirmed: boolean;
  framingConfirmed: boolean;
}
export interface Delivery { name: string; actor: string; items: DeliveryItem[] }
export interface Backup { id: string; name: string; createdAt: number; files: number }

// Only the user-selected file contents cross the boundary on import. Rust owns project paths.
export const api = {
  projects: () => invoke<Project[]>("projects"),
  create: (input: ProjectInput) => invoke<Project>("create_project", { input }),
  save: (projectId: string, input: ProjectInput) => invoke<Project>("save_project", { projectId, input }),
  history: (projectId: string) => invoke<Project[]>("style_history", { projectId }),
  settings: () => invoke<Settings>("settings"),
  diagnose: (settings: Settings) => invoke<Diagnosis>("diagnose", { settings }),
  snapshot: (projectId: string) => invoke<Snapshot>("snapshot", { projectId }),
  trends: (projectId: string) => invoke<Trend[]>("list_trends", { projectId }),
  addTrend: (projectId: string, input: TrendInput) => invoke<Trend[]>("add_trend", { projectId, input }),
  models: () => invoke<string[]>("lm_models"),
  plan: (projectId: string, input: Brief) => invoke<Plan>("plan_prompt", { projectId, ...input }),
  references: (projectId: string) => invoke<Reference[]>("references", { projectId }),
  derive: (projectId: string, jobId: string) => invoke<Reference>("derive_reference", { projectId, jobId }),
  importReference: (projectId: string, name: string, base64: string, rightsConfirmed: boolean) =>
    invoke<Reference>("import_reference", { projectId, name, base64, rightsConfirmed }),
  referenceImage: (projectId: string, referenceId: string) =>
    invoke<string>("reference_image", { projectId, referenceId }),
  preview: (projectId: string, batch: Batch) => invoke<Combo[]>("preview_batch", { projectId, batch }),
  enqueue: (projectId: string, batch: Batch) => invoke<Snapshot>("enqueue_batch", { projectId, batch }),
  automatic: (projectId: string, referenceId: string, version: number, seed: string) =>
    invoke<Snapshot>("automatic_character", { projectId, referenceId, version, seed }),
  pause: (projectId: string, paused: boolean) => invoke<Snapshot>("pause_queue", { projectId, paused }),
  cancel: (projectId: string, jobId: string) => invoke<Snapshot>("cancel_job", { projectId, jobId }),
  resolve: (projectId: string, jobId: string, action: "retry_check" | "abandon", actor: string, reason: string) =>
    invoke<Snapshot>("resolve_job", { projectId, jobId, action, actor, reason }),
  reduce: (projectId: string, jobId: string, width: number, height: number) =>
    invoke<Snapshot>("reduced_job", { projectId, jobId, width, height }),
  retry: (projectId: string, jobId: string) => invoke<Snapshot>("retry_job", { projectId, jobId }),
  image: (projectId: string, jobId: string) => invoke<string>("image_data", { projectId, jobId }),
  trash: (projectId: string, jobId: string) => invoke<Snapshot>("trash_asset", { projectId, jobId }),
  restoreAsset: (projectId: string, jobId: string) => invoke<Snapshot>("restore_asset", { projectId, jobId }),
  reviews: (projectId: string, jobId: string) => invoke<Review[]>("reviews", { projectId, jobId }),
  review: (projectId: string, jobId: string, input: ReviewInput) =>
    invoke<Review[]>("review_asset", { projectId, jobId, input }),
  export: (projectId: string, jobId: string, input: ExportInput) =>
    invoke<string>("export_png", { projectId, jobId, ...input }),
  rights: (projectId: string, jobId: string) => invoke<Rights>("rights", { projectId, jobId }),
  record: (projectId: string, jobId: string, input: RightsInput) =>
    invoke<Rights>("record_rights", { projectId, jobId, input }),
  maskRights: (projectId: string, digest: string) => invoke<Rights>("mask_rights", { projectId, digest }),
  recordMask: (projectId: string, input: RightsInput) => invoke<Rights>("record_mask_rights", { projectId, input }),
  deliver: (projectId: string, request: Delivery) => invoke<string>("deliver", { projectId, request }),
  backup: (projectId: string) => invoke<Backup>("backup_project", { projectId }),
  backups: () => invoke<Backup[]>("backups"),
  restore: (backupId: string) => invoke<Project>("restore_project", { backupId }),
};
