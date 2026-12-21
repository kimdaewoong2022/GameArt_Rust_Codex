import { useEffect, useState } from "react";
import { ArchiveRestore, HardDrive, LoaderCircle } from "lucide-react";
import { api, type Backup, type Project, type Snapshot } from "./api";
import { timestamp } from "./plan";

export function Backups({ snapshot, restored, operating }: {
  snapshot?: Snapshot; restored: (item: Project) => void; operating?: (value: boolean) => void;
}) {
  const [items, setItems] = useState<Backup[]>([]);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const active = snapshot?.jobs.some(job => ["submitting", "submitted", "running", "saving"].includes(job.state));
  useEffect(() => {
    let current = true;
    api.backups().then(list => { if (current) setItems(list); })
      .catch(e => { if (current) setError(String(e)); }).finally(() => { if (current) setBusy(false); });
    return () => { current = false; };
  }, []);
  async function run(task: () => Promise<void>) {
    if (busy) return;
    setError(""); setNotice(""); setBusy(true); operating?.(true);
    try { await task(); } catch (e) { setError(String(e)); } finally { setBusy(false); operating?.(false); }
  }
  return <fieldset className="two-col diagnostic" disabled={busy}>
    <section className="panel padded stack">
      <h2 className="flex"><HardDrive />프로젝트 백업</h2>
      {snapshot && <>
        <strong>{snapshot.project.name}</strong>
        <p>프로젝트 DB, 원본, 참조 이미지와 납품 자료를 로컬에 저장합니다. 공유 모델 파일은 포함되지 않습니다.</p>
        {active && <p className="warn">현재 실행 중인 작업이 끝나면 백업할 수 있습니다.</p>}
        <button className="primary" disabled={!!active} onClick={() => void run(async () => {
          const backup = await api.backup(snapshot.project.id);
          setItems(rows => [backup, ...rows]); setNotice(`${backup.files}개 파일을 백업했습니다.`);
        })}>현재 프로젝트 백업</button>
      </>}
      <p>복원 시 파일 해시와 연결을 검사하고 별도 프로젝트를 만듭니다. 기존 프로젝트는 그대로 유지됩니다.</p>
      <div className="blockers">
        <strong className="warn">복원된 프로젝트에서 달라지는 점</strong>
        <ul>
          <li>중복 생성을 막기 위해 이전 대기 작업을 취소합니다. 필요하면 대기열에서 설정을 불러와 다시 등록하세요.</li>
          <li>기존 납품물은 증빙 폴더에 보관합니다.</li>
          <li>다시 사용하거나 납품하기 전에 권리 검토와 승인이 필요합니다.</li>
        </ul>
      </div>
      {busy && <LoaderCircle className="spin" />}
      {error && <p className="danger" role="alert">{error}</p>}
      {notice && <p className="ok" role="status">{notice}</p>}
    </section>
    <section className="panel report">
      <header><h2>백업 목록 <small>{items.length}개</small></h2></header>
      {items.map(backup => <div key={backup.id} className="check-row row">
        <div><strong>{backup.name}</strong>
          <p>{timestamp(backup.createdAt)} · 파일 {backup.files}개</p><small>{backup.id}</small>
        </div>
        <button className="outline" onClick={() => void run(async () => restored(await api.restore(backup.id)))}>
          <ArchiveRestore />새 프로젝트로 복원
        </button>
      </div>)}
      {!items.length && !busy && <div className="placeholder">저장된 백업이 없습니다.</div>}
    </section>
  </fieldset>;
}
