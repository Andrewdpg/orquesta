import { errorText } from "../lib/format";
import { useEffect, useState } from "react";
import { fetchFolders, type ServerDirs } from "../api";
import { Modal } from "./Modal";
import { useMessages } from "../i18n";

export function FolderPicker({
  initial,
  onClose,
  onPick,
}: {
  initial?: string | null;
  onClose: () => void;
  onPick: (path: string) => void;
}) {
  const m = useMessages().common;
  const [rawData, setData] = useState<ServerDirs | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  function openItem(path?: string) {
    setLoading(true);
    setError(null);
    fetchFolders(path)
      .then(setData)
      .catch((e) => setError(errorText(e)))
      .finally(() => setLoading(false));
  }

  useEffect(() => {
    openItem(initial ?? undefined);
// The initial folder only matters when the picker opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <Modal title={m.chooseFolder} eyebrow={m.existingProject} closeLabel={m.close} className="folder-picker" pinned={loading} onClose={onClose}>
      <div className="modal-form">
        <div className="folder-current">
          <button type="button" className="button" onClick={() => rawData?.parent && openItem(rawData.parent)} disabled={!rawData?.parent || loading}>
            {m.up}
          </button>
          <code title={rawData?.path}>{rawData?.path ?? "…"}</code>
        </div>
        {loading ? <p className="muted">{m.readingFolders}</p> : null}
        {error ? <p className="panel-alert">{error}</p> : null}
        {!loading && !error && !rawData?.dirs.length ? <p className="muted">{m.noSubfolders}</p> : null}
        {!loading && rawData?.dirs.length ? (
          <div className="folder-list">
            {rawData.dirs.map((c) => (
              <button type="button" className="folder-row" key={c.path} onClick={() => openItem(c.path)}>
                <span className="folder-name">▸ {c.name}</span>
                <span className="folder-tags">
                  {c.git ? <span>{m.repo}</span> : null}
                  {c.orquesta ? <span>orquesta</span> : null}
                </span>
              </button>
            ))}
          </div>
        ) : null}
        <div className="modal-actions">
          <button type="button" className="button" onClick={onClose}>{m.cancel}</button>
          <button type="button" className="button primary" onClick={() => rawData && onPick(rawData.path)} disabled={!rawData || loading}>
            {m.useThisFolder}
          </button>
        </div>
      </div>
    </Modal>
  );
}
