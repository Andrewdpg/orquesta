import { errorText } from "../../lib/format";
import { Modal } from "../../ui/Modal";
import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { postChain, type ChainCreated, type Project } from "../../api";
import { useMessages } from "../../i18n";
import { intentLabel } from "../job/journey";

/// «New journey»: a template and what it is for. It makes the jobs, linked, and runs nothing.
export function NewChain({
  project,
  after,
  template: initial,
  onClose,
  onCreated,
}: {
  project: Project;
  /** A job of this project the journey continues: its first job starts from it. */
  after?: string;
  /** The template chosen when the dialog opens. */
  template?: string;
  onClose: () => void;
  /** The project that holds the jobs: this one, or the new worktree's. */
  onCreated: (project: string) => void;
}) {
  const m = useMessages().project;
  const intentNames = useMessages().chat.intentNames;
  const queryClient = useQueryClient();
  const usable = project.chains.filter((c) => !c.error);
  const [template, setTemplate] = useState(initial ?? usable[0]?.name ?? "");
  const [task, setTask] = useState("");
  const [name, setName] = useState("");
  const [module, setModule] = useState("");
  const [worktree, setWorktree] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  /** A job started as another intent: say so before leaving the dialog. */
  const [made, setMade] = useState<ChainCreated | null>(null);
  const chosen = project.chains.find((c) => c.name === template);

  async function create(e: FormEvent) {
    e.preventDefault();
    if (saving) return;
    if (!task.trim()) return setError(m.needTask);
    setSaving(true);
    setError(null);
    try {
      const r = await postChain(project.id, {
        template,
        task: task.trim(),
        name: name.trim() || undefined,
        module: module.trim() || undefined,
        after,
        worktree: after ? false : worktree,
      });
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
      if (r.degraded.length) setMade(r);
      else onCreated(r.project);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  if (made) {
    return (
      <Modal title={m.chainCreated(made.jobs.length)} pinned onClose={onClose}>
        <div className="modal-form">
          {made.degraded.map((d) => (
            <p key={d.job} className="panel-alert">{m.chainDegraded(d.job, d.asked, d.used)}</p>
          ))}
          <div className="modal-actions">
            <button type="button" className="button primary" onClick={() => onCreated(made.project)}>{m.chainContinue}</button>
          </div>
        </div>
      </Modal>
    );
  }

  return (
    <Modal title={m.newChain} eyebrow={project.name} closeLabel={m.close} pinned={saving} onClose={onClose}>
      <form className="modal-form" onSubmit={create}>
        <p className="sub">{m.newChainHint}</p>
        <label className="field">
          <span>{m.chainTemplate}</span>
          <select value={template} onChange={(e) => setTemplate(e.target.value)} disabled={saving}>
            {project.chains.map((c) => (
              <option key={c.name} value={c.name} disabled={Boolean(c.error)}>
                {c.name}{c.description ? ` · ${c.description}` : ""}
              </option>
            ))}
          </select>
        </label>
        {chosen && !chosen.error ? <p className="grey">{m.chainJobs(chosen.jobs.map((j) => `${j.name} (${intentLabel(j.intent, intentNames) ?? j.intent})`))}</p> : null}
        {chosen?.error ? <p className="panel-alert">{m.chainInvalid(chosen.error)}</p> : null}
        <label className="field">
          <span>{m.chainTask}</span>
          <textarea value={task} onChange={(e) => setTask(e.target.value)} autoFocus disabled={saving} rows={3} placeholder={m.chainTaskPlaceholder} />
        </label>
        <label className="field">
          <span>{m.chainName}</span>
          <input value={name} onChange={(e) => setName(e.target.value)} disabled={saving} placeholder={m.chainNamePlaceholder} />
        </label>
        <label className="field">
          <span>{m.chainModule}</span>
          <input value={module} onChange={(e) => setModule(e.target.value)} disabled={saving} placeholder={m.chainModulePlaceholder} />
        </label>
        {after ? <p className="grey">{m.chainAfter(after)}</p> : <label className="field">
          <span className="check-line"><input type="checkbox" checked={worktree} onChange={(e) => setWorktree(e.target.checked)} disabled={saving} /> {m.chainInWorktree}</span>
        </label>}
        {error ? <p className="panel-alert">{error}</p> : null}
        <div className="modal-actions">
          <button type="button" className="button" onClick={onClose} disabled={saving}>{m.cancel}</button>
          <button type="submit" className="button primary" disabled={saving || !usable.length || !task.trim()}>
            {saving ? m.chainCreating : m.chainCreate}
          </button>
        </div>
      </form>
    </Modal>
  );
}
