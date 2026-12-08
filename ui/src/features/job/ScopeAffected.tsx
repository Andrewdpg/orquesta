import { useJob } from "./JobContext";
import { useMessages } from "../../i18n";
import { scopeFixMessage } from "./scopeText";

/// Finished steps the scope changed under: keep them, or redo them narrowed to the scope.
export function ScopeAffected() {
  const { project: p, job: j, scope, readOnly, busy: working, running, d, onAction } = useJob();
  const busy = working || running;
  const project = p.id;
  const job = j.job;
  /** Names of the done steps older than the current scope. */
  const affected = d?.scope_affected ?? [];
  const m = useMessages().job.scope;
  if (!affected.length) return null;

  const redo = (step: string) =>
    onAction({ project, job, action: "fix", message: scopeFixMessage(step, scope, m), seen: false });
  const keep = (step: string) => onAction({ project, job, action: "scope-ack", steps: [step] });

  return (
    <div className="notice-line" role="status">
      <p>{m.affectedBanner(affected.join(", "))}</p>
      {readOnly
        ? null
        : affected.map((step) => (
            <div key={step} className="actions">
              <span className="question-id">{step}</span>
              <button type="button" className="button" disabled={busy} onClick={() => void redo(step)}>{m.redoNarrowed}</button>
              <button type="button" className="button" disabled={busy} onClick={() => void keep(step)}>{m.keepAsIs}</button>
            </div>
          ))}
    </div>
  );
}
