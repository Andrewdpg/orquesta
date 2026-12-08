import { errorText } from "../../lib/format";
import { Modal } from "../../ui/Modal";
import { useState, type FormEvent } from "react";
import type { Project } from "../../api";
import { useMessages } from "../../i18n";

/** «New worktree» of a project: a branch (and the commit a new one starts from), nothing else. */
export function NewWorktree({
  project,
  onClose,
  onCreate,
  onCreated,
}: {
  project: Project;
  onClose: () => void;
  onCreate: (project: string, branch: string, base?: string) => Promise<string>;
  onCreated: (id: string) => void;
}) {
  const m = useMessages().project;
  const [branch, setBranch] = useState("");
  const [base, setBase] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  async function create(e: FormEvent) {
    e.preventDefault();
    if (saving) return;
    if (!branch.trim()) return setError(m.needBranch);
    setSaving(true);
    setError(null);
    try {
      onCreated(await onCreate(project.id, branch.trim(), base.trim() || undefined));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Modal title={m.newWorktree} eyebrow={project.name} closeLabel={m.close} pinned={saving} onClose={onClose}>
      <form className="modal-form" onSubmit={create}>
        <p className="sub">{m.newWorktreeHint(project.name)}</p>
        <label className="field">
          <span>{m.branchLabel}</span>
          <input value={branch} onChange={(e) => setBranch(e.target.value)} autoFocus disabled={saving} placeholder={m.branchPlaceholder} />
        </label>
        <label className="field">
          <span>{m.baseLabel}</span>
          <input value={base} onChange={(e) => setBase(e.target.value)} disabled={saving} placeholder={m.basePlaceholder} />
        </label>
        {error ? <p className="panel-alert">{error}</p> : null}
        <div className="modal-actions">
          <button type="button" className="button" onClick={onClose} disabled={saving}>{m.cancel}</button>
          <button type="submit" className="button primary" disabled={saving || !branch.trim()}>
            {saving ? m.creating : m.createWorktree}
          </button>
        </div>
      </form>
    </Modal>
  );
}
