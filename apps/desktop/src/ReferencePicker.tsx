import * as Dialog from "@radix-ui/react-dialog";
import { Check, ImagePlus, LoaderCircle, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api, type Reference } from "./api";
import "./reference.css";

const formats = ["image/png", "image/jpeg", "image/webp"];
const accepted = [...formats, ".png", ".jpg", ".jpeg", ".webp"].join(",");

function ImportDialog({ projectId, file, cancel, apply }: {
  projectId: string; file: File; cancel: () => void; apply: (reference: Reference) => void;
}) {
  const [src, setSrc] = useState("");
  const [size, setSize] = useState("");
  const [error, setError] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    // Windows may lack a MIME association for WebP. Rust checks the actual bytes.
    const supported = file.type ? formats.includes(file.type) : /\.(png|jpe?g|webp)$/i.test(file.name);
    if (!file.size || file.size > 16 * 1024 * 1024 || !supported) {
      setError("16 MiB 이하의 PNG, JPEG 또는 WebP 이미지를 선택하세요.");
      return;
    }
    const reader = new FileReader();
    reader.onload = () => setSrc(String(reader.result));
    reader.onerror = () => setError("파일을 읽을 수 없습니다. 파일 위치와 접근 권한을 확인하세요.");
    reader.readAsDataURL(file);
    return () => reader.abort();
  }, [file]);
  const valid = !!size && confirmed && !busy;
  const register = async () => {
    if (!valid) return;
    setBusy(true);
    setError("");
    try {
      apply(await api.importReference(projectId, file.name, src.slice(src.indexOf(",") + 1), confirmed));
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return <Dialog.Root open onOpenChange={open => { if (!open && !busy) cancel(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="scrim" />
      <Dialog.Content className="panel stack reference-dialog">
        <Dialog.Title>참조 이미지 등록</Dialog.Title>
        {src && <img alt="등록할 참조 이미지" src={src} onLoad={event => {
          const { naturalWidth: w, naturalHeight: h } = event.currentTarget;
          if (!w || !h || w > 8192 || h > 8192 || w * h > 4096 ** 2 || Math.max(w, h) > 16 * Math.min(w, h)) {
            setError("각 변은 최대 8,192px, 전체는 16,777,216픽셀 이하입니다. 긴 변은 짧은 변의 16배 이하여야 합니다.");
            return;
          }
          setSize(`${w} × ${h} px`);
        }} onError={() => setError("이미지를 표시할 수 없습니다. 파일 형식과 손상 여부를 확인하세요.")} />}
        <div><strong>{file.name}</strong> <small>{size}</small></div>
        <Dialog.Description>이 프로젝트에 PNG 사본을 저장합니다. 투명한 부분은 흰색으로 채워지며, 실제 생성 시 로컬 ComfyUI에 전달됩니다.</Dialog.Description>
        {error && <p className="danger" role="alert">{error}</p>}
        <label className="flex"><input type="checkbox" checked={confirmed} disabled={!size || busy}
          onChange={e => setConfirmed(e.target.checked)} />이 이미지를 AI 편집에 사용할 권한이 있습니다.</label>
        <footer className="flex">
          <Dialog.Close className="outline" disabled={busy}>취소</Dialog.Close>
          <button className="primary stretch" disabled={!valid} onClick={register}>
            {busy ? <LoaderCircle className="spin" /> : <Check />}등록하고 사용
          </button>
        </footer>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

export function useReferences(projectId: string) {
  const [items, setItems] = useState<Reference[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    api.references(projectId).then(list => {
      if (!active) return;
      // Imports can finish before the initial list request returns.
      setItems(added => {
        const ids = new Set(added.map(item => item.id));
        return [...added, ...list.filter(item => !ids.has(item.id))];
      });
    }).catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [projectId]);
  return { items, setItems, error };
}

export function ReferencePicker({ projectId, selected, image, onSelect, file, pick }: {
  projectId: string;
  selected?: string | null;
  image: { src: string; error: string };
  onSelect: (reference?: Reference) => void;
  file?: File;
  pick: (file?: File) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const { items, setItems, error } = useReferences(projectId);
  return <section className="reference-picker">
    <div className="row">
      <label htmlFor="reference">참조 이미지 <small>선택 사항</small></label>
      <button className="text-link" onClick={() => input.current?.click()}>
        <ImagePlus />{selected ? "다른 파일 선택" : "파일 선택"}
      </button>
      <input hidden id="reference" ref={input} type="file" accept={accepted} onChange={event => {
        const chosen = event.target.files?.[0];
        event.target.value = "";
        if (chosen) pick(chosen);
      }} />
    </div>
    {items.length || selected ? <div className="flex reference-selection">
      {image.src && <img alt="선택한 참조 이미지" src={image.src} />}
      <select className="stretch" aria-label="프로젝트 참조 이미지" value={selected ?? ""}
        onChange={e => onSelect(items.find(r => r.id === e.target.value))}>
        <option value="">참조 없이 시작</option>
        {selected && !items.some(r => r.id === selected) && <option value={selected}>참조 이미지 · {selected.slice(0, 8)}</option>}
        {items.map(r => <option key={r.id} value={r.id}>{r.name} · {r.width} × {r.height} · {r.sha256.slice(0, 8)}</option>)}
      </select>
      {selected && <button className="icon" title="이번 작업에서 참조 해제" aria-label="참조 해제"
        onClick={() => onSelect()}><X /></button>}
    </div> : <p>PNG, JPEG, WebP 한 장을 선택해 편집할 수 있습니다. 최대 16 MiB</p>}
    {selected && !image.error && !image.src && <p role="status">참조 이미지 확인 중…</p>}
    {(image.error || error) && <p className="danger" role="alert">{image.error || error}</p>}
    {file && <ImportDialog file={file} projectId={projectId} cancel={() => pick()} apply={reference => {
      setItems(list => [reference, ...list.filter(item => item.id !== reference.id)]);
      onSelect(reference);
      pick();
    }} />}
  </section>;
}
