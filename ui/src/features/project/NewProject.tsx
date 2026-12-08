import { errorText } from "../../lib/format";
import { Modal } from "../../ui/Modal";
import { Segmented } from "../../ui/Segmented";
import { useState, type FormEvent } from "react";
import type { Workspace } from "../../api";
import { FolderPicker } from "../../ui/FolderPicker";
import { useMessages } from "../../i18n";

export function NewProject({
  workspace,
  onClose,
  onCreate,
  onCreated,
}: {
  workspace: Workspace;
  onClose: () => void;
  onCreate: (name: string, path?: string) => Promise<string>;
  onCreated: (id: string) => void;
}) {
  const m = useMessages().project;
  const [mode, setPlanMode] = useState<"new" | "existing">("new");
  const [path, setPath] = useState("");
  const [picker, setPicker] = useState(false);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  async function create(e: FormEvent) {
    e.preventDefault();
    if (saving) return;
    if (!name.trim()) {
      setError(m.needName);
      return;
    }
    if (mode === "existing" && !path) {
      setError(m.pickFolder);
      return;
    }
    setSaving(true);
    setError(null);
    try {
      const id = await onCreate(name.trim(), mode === "existing" ? path : undefined);
      onCreated(id);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Modal title={m.newProjectTitle} eyebrow={workspace.name} closeLabel={m.close} pinned={saving || picker} onClose={onClose}>
      <form className="modal-form" onSubmit={create}>
        <Segmented selected={mode} className="folder-mode" role="tablist" aria-label={m.sourceLabel}>
          <button type="button" className={mode === "new" ? "on" : ""} onClick={() => setPlanMode("new")} disabled={saving}>{m.modeNew}</button>
          <button type="button" className={mode === "existing" ? "on" : ""} onClick={() => setPlanMode("existing")} disabled={saving}>{m.modeExisting}</button>
        </Segmented>
        <label className="field">
          <span>{m.name}</span>
          <input value={name} onChange={(e) => setName(e.target.value)} autoFocus disabled={saving} placeholder={m.newProjectTitle} />
        </label>
        {mode === "existing" ? (
          <div className="field">
            <span>{m.folder}</span>
            <div className="folder-select">
              <code title={path}>{path || m.noFolder}</code>
              <button type="button" className="button" onClick={() => setPicker(true)} disabled={saving}>{m.chooseFolder}</button>
            </div>
          </div>
        ) : null}
        {error ? <p className="panel-alert">{error}</p> : null}
        <div className="modal-actions">
          <button type="button" className="button" onClick={onClose} disabled={saving}>{m.cancel}</button>
          <button type="submit" className="button primary" disabled={saving || !name.trim() || (mode === "existing" && !path)}>
            {saving ? m.creating : m.create}
          </button>
        </div>
      </form>

      {picker ? (
        <FolderPicker
          initial={path || undefined}
          onClose={() => setPicker(false)}
          onPick={(r) => {
            setPath(r);
            setPicker(false);
            if (!name.trim()) setName(r.split("/").filter(Boolean).at(-1) ?? "");
          }}
        />
      ) : null}
    </Modal>
  );
}
