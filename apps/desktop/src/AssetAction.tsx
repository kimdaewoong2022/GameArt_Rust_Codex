import * as Dialog from "@radix-ui/react-dialog";
import { LoaderCircle, RotateCcw, Trash2, X } from "lucide-react";
import { useRef, useState } from "react";
import type { Job } from "./api";
import { isTrashed, jobName, timestamp } from "./plan";
import { useImage } from "./useImage";
import "./trash.css";

export type MoveAsset = (job: Job) => Promise<void>;

export function AssetAction({ job, move, disabled, src, compact }: {
  job: Job; move: MoveAsset; disabled?: boolean; src?: string; compact?: boolean;
}) {
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const pending = useRef(false);
  const restore = isTrashed(job);
  const Icon = restore ? RotateCcw : Trash2;
  const label = restore ? "복원" : "삭제";
  const submit = async () => {
    if (pending.current || disabled) return;
    pending.current = true;
    setBusy(true); setError("");
    try {
      await move(job);
      setShow(false);
    } catch (e) { setError(e instanceof Error ? e.message : String(e)); }
    finally { pending.current = false; setBusy(false); }
  };
  return <Dialog.Root open={show} onOpenChange={value => {
    if (pending.current) return;
    setShow(value); setError("");
  }}>
    <Dialog.Trigger asChild>
      <button type="button" className={`asset-action ${restore ? "restore" : "remove"} ${compact ? "compact" : ""}`}
        data-action={restore ? "restore" : "trash"} title={restore ? "검수 목록으로 복원" : "휴지통으로 이동"}
        aria-label={compact ? `${jobName(job)} 시드 ${job.seed} ${label}` : label} disabled={disabled}>
        <Icon />{(!compact || restore) && label}
      </button>
    </Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="scrim asset-confirm-overlay" />
      <Dialog.Content className="action-dialog panel stack asset-confirm">
        <Dialog.Title>{restore ? "검수 목록으로 복원할까요?" : "이미지를 휴지통으로 옮길까요?"}</Dialog.Title>
        <div className="flex asset-confirm-info">
          {src && <img alt="" src={src} />}
          <div>
            <strong>{jobName(job)}</strong>
            <p>시드 {job.seed} · 스타일 v{job.version} · {job.width} × {job.height}px</p>
            <small>{timestamp(job.createdAt)} · {job.id.slice(0, 8)}</small>
          </div>
        </div>
        <Dialog.Description>{restore
          ? "원본과 검수 이력을 그대로 복원합니다. 납품하려면 채택 상태와 사용 권한이 유효해야 합니다."
          : "검수 목록과 납품 대상에서 제외합니다. 원본 파일과 검수 이력은 보관하며 휴지통에서 복원할 수 있습니다."}
        </Dialog.Description>
        {error && <p className="danger" role="alert">{error}</p>}
        <footer className="flex">
          <Dialog.Close className="outline" disabled={busy}>취소</Dialog.Close>
          <button className={restore ? "primary" : "confirm-delete"} disabled={busy} onClick={submit}
            data-action="confirm">{busy ? <LoaderCircle className="spin" /> : <Icon />}
            {restore ? "이미지 복원" : "휴지통으로 이동"}
          </button>
        </footer>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

// A trashed original may be inspected, but review, reuse and delivery are unavailable.
export function TrashDetail({ projectId, job, close, move, status }: {
  projectId: string; job: Job; close: () => void; move: MoveAsset; status: string;
}) {
  const image = useImage(projectId, job.id);
  return <Dialog.Root open onOpenChange={value => { if (!value) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="scrim" />
      <Dialog.Content className="viewer panel trash-detail" aria-describedby={undefined}>
        <header className="row">
          <Dialog.Title className="flex"><Trash2 />휴지통 · {jobName(job)}</Dialog.Title>
          <Dialog.Close className="icon" aria-label="닫기"><X /></Dialog.Close>
        </header>
        <div className="trash-image">
          {image.error ? <p role="alert" className="danger">{image.error}</p>
            : image.src ? <img src={image.src} alt="휴지통 이미지" /> : <LoaderCircle className="spin" />}
        </div>
        <aside>
          <h3>보관 정보</h3>
          <dl>
            <div><dt>휴지통 이동</dt><dd>{timestamp(job.trashedAt!)}</dd></div>
            <div><dt>생성</dt><dd>{timestamp(job.createdAt)}</dd></div>
            <div><dt>크기</dt><dd>{job.width} × {job.height}px</dd></div>
            <div><dt>시드</dt><dd>{job.seed}</dd></div>
            <div><dt>검수 상태</dt><dd>{status}</dd></div>
          </dl>
          <p>휴지통에 있는 동안에는 비교, 검수, 재사용 및 납품이 제한됩니다.</p>
          <AssetAction job={job} move={move} src={image.src} />
        </aside>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
