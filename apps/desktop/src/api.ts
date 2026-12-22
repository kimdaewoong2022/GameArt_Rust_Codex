import { Channel, invoke } from "@tauri-apps/api/core";
import type { Field } from "./prompt/catalog";

export interface StyleImages {
  styleReferenceId?: string;
  secondaryStyleReferenceId?: string;
  useStyleSwatches?: boolean;
  paletteStrength?: number;
}
export interface Style extends StyleImages {
  technique?: string;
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
export interface PortraitCrop { x: number; y: number; size: number }
export interface Identity {
  mode: "pose" | "outfit" | "expression";
  anchorId: string;
  face: PortraitCrop;
  regions?: RearPatch[];
}
export interface Batch {
  projectStyle?: boolean;
  lowMemory?: boolean;
  identity?: Identity;
  portraitCrop?: PortraitCrop | null;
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
  version?: number;
  projectStyle?: boolean;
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
export interface IdeaRequest {
  count: number;
  projectStyle?: boolean;
  clearIdleCache?: boolean;
  modelId: string;
  kind: Kind;
  version: number;
  genre: string;
  brief: string;
  fixed: Record<string, string>;
  avoid: string[];
}
export interface PromptIdea {
  title: string;
  fields: Partial<Record<Field, { label: string; text: string }>>;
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
export interface Job extends Omit<Batch, "views" | "seeds" | "excluded">, StyleImages {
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
  identityMatch?: PortraitCrop;
  identityScore?: number;
  retryOf?: string | null;
  trashedAt?: number | null;
}
export interface Snapshot {
  project: Project;
  paused: boolean;
  jobs: Job[];
  reductionOffer?: { jobId: string; width: number; height: number; count: number } | null;
}
export interface Settings {
  modelDir: string;
  comfyPort: number;
  lmPort: number;
  dedicatedComfy?: boolean;
  lowMemory?: boolean;
  serverBackend?: "cuda" | "cpu" | "xpu";
}
interface GpuMemory {
  name: string;
  index: number | null;
  vramTotal: number | null;
  vramFree: number | null;
}
export interface Hardware {
  os: string;
  arch: string;
  ramTotal: number | null;
  ramFree: number | null;
  nvidiaSmi: boolean;
  gpus: (GpuMemory & { driver: string | null })[];
  drives: { name: string; free: number | null; total: number | null }[];
}
export interface ServerStats {
  version: string;
  backend?: string;
  memoryFlags?: string[];
  pytorchVersion: string | null;
  ramTotal: number | null;
  ramFree: number | null;
  cudaDevice: number | null;
  devices: (GpuMemory & { kind: string })[];
}
export interface TrialRequest {
  fingerprint: string;
  width: number;
  height: number;
  edit: boolean;
}
export interface TrialRecord extends TrialRequest {
  lowMemory?: boolean;
  at: number;
  elapsedMs: number;
  success: boolean;
  detail: string;
}
export interface Diagnosis {
  settings: Settings;
  checks: { name: string; status: "ok" | "warning" | "error"; detail: string }[];
  ready: boolean;
  editReady: boolean;
  lowMemoryEditReady?: boolean;
  status: "READY" | "MODEL_ONLY" | "BLOCKED" | "SETTINGS_INVALID";
  hardware?: Hardware;
  server?: ServerStats | null;
  fingerprint?: string;
  trials?: TrialRecord[];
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
  diagnose: (settings: Settings, saveDefaults = false) => invoke<Diagnosis>("diagnose", { settings, saveDefaults }),
  trial: (request: TrialRequest) => invoke<Diagnosis>("generation_trial", { ...request }),
  snapshot: (projectId: string) => invoke<Snapshot>("snapshot", { projectId }),
  trends: (projectId: string) => invoke<Trend[]>("list_trends", { projectId }),
  addTrend: (projectId: string, input: TrendInput) => invoke<Trend[]>("add_trend", { projectId, input }),
  models: (ideas?: boolean) => ideas ? invoke<string[]>("lm_models", { ideas: true }) : invoke<string[]>("lm_models"),
  ideas: (projectId: string, input: IdeaRequest, onBatch: (batch: PromptIdea[]) => void) =>
    invoke<PromptIdea[]>("prompt_ideas", { projectId, input, onBatch: new Channel<PromptIdea[]>(onBatch) }),
  plan: (projectId: string, input: Brief) => invoke<Plan>("plan_prompt", { projectId, input }),
  references: (projectId: string) => invoke<Reference[]>("references", { projectId }),
  derive: (projectId: string, jobId: string) => invoke<Reference>("derive_reference", { projectId, jobId }),
  deriveStyle: (projectId: string, jobId: string) => invoke<Reference>("derive_style_reference", { projectId, jobId }),
  deriveExpression: (projectId: string, jobId: string) =>
    invoke<Reference>("derive_expression_reference", { projectId, jobId }),
  importReference: (projectId: string, name: string, base64: string, rightsConfirmed: boolean) =>
    invoke<Reference>("import_reference", { projectId, name, base64, rightsConfirmed }),
  referenceImage: (projectId: string, referenceId: string) =>
    invoke<string>("reference_image", { projectId, referenceId }),
  preview: (projectId: string, batch: Batch) => invoke<Combo[]>("preview_batch", { projectId, batch }),
  enqueue: (projectId: string, batch: Batch) => invoke<Snapshot>("enqueue_batch", { projectId, batch }),
  automatic: (projectId: string, referenceId: string, version: number, seed: string, lowMemory?: boolean) =>
    invoke<Snapshot>("automatic_character", { projectId, referenceId, version, seed, lowMemory }),
  pause: (projectId: string, paused: boolean) => invoke<Snapshot>("pause_queue", { projectId, paused }),
  cancel: (projectId: string, jobId: string) => invoke<Snapshot>("cancel_job", { projectId, jobId }),
  resolve: (projectId: string, jobId: string, action: "retry_check" | "abandon", actor: string, reason: string) =>
    invoke<Snapshot>("resolve_job", { projectId, jobId, action, actor, reason }),
  reduce: (projectId: string, jobId: string, width: number, height: number) =>
    invoke<Snapshot>("reduced_job", { projectId, jobId, width, height }),
  resolveReduction: (projectId: string, jobId: string, apply: boolean) =>
    invoke<Snapshot>("resolve_reduction", { projectId, jobId, apply }),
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
