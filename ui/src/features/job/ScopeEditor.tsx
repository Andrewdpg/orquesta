import { useState } from "react";
import type { Decision } from "../../api";
import { useMessages } from "../../i18n";
import { candidates } from "../decisions/scopeOffer";
import { parsePaths, pathsText, scopeChipLabel, type ScopeFields } from "./scopeText";

/// The three path lists as the editor sends them.
export type ScopePaths = { inside: string[]; outside: string[]; context: string[] };

/// The chip in the job header: the scope at a glance, and the button that opens the editor.
export function ScopeChip({
  id,
  scope,
  open,
  readOnly,
  onOpenChange,
}: {
  id: string;
  scope: ScopeFields;
  open: boolean;
  readOnly: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const m = useMessages().job.scope;
  const label = scopeChipLabel(scope, m);
  if (readOnly) return <span className="chip">{label}</span>;
  return (
    <button
      type="button"
      className="chip"
      aria-expanded={open}
      aria-controls={id}
      title={m.chipTitle}
      onClick={() => onOpenChange(!open)}
    >
      {label}
    </button>
  );
}

/// The editor under the header. `prefill` is set when it opens from the offer: then its paths are the
/// ones the closed questions suggest, and saving with outside paths lists the open questions they name.
export function ScopePanel({
  id,
  scope,
  prefill,
  openQuestions,
  busy,
  onSave,
  onClose,
}: {
  id: string;
  scope: ScopeFields;
  prefill: ScopeFields | null;
  /// The job's decisions; the ones still open are offered when they name an out-of-scope path.
  openQuestions: Decision[];
  busy: boolean;
  /// `questions` is null for a plain save; otherwise the open questions to close as out of scope.
  onSave: (paths: ScopePaths, questions: string[] | null) => Promise<boolean>;
  onClose: () => void;
}) {
  const m = useMessages().job.scope;
  const source = prefill ?? scope;
  const [inside, setInside] = useState(() => pathsText(source.inside));
  const [outside, setOutside] = useState(() => pathsText(source.outside));
  const [context, setContext] = useState(() => pathsText(source.context));
  // null: the checklist is not shown yet; otherwise the ids that stay checked.
  const [picked, setPicked] = useState<string[] | null>(null);

  const paths: ScopePaths = { inside: parsePaths(inside), outside: parsePaths(outside), context: parsePaths(context) };
  const pool = candidates(openQuestions, paths.outside);
  const checklist = pool.length > 0 && picked !== null && prefill !== null;
  const unchanged = [
    [paths.inside, scope.inside ?? []],
    [paths.outside, scope.outside ?? []],
    [paths.context, scope.context ?? []],
  ].every(([now, saved]) => now.join("\n") === saved.join("\n"));

  const save = async () => {
    if (prefill !== null && pool.length && picked === null) {
      setPicked(pool.map((q) => q.id));
      return;
    }
    const questions = checklist ? pool.map((q) => q.id).filter((id) => picked!.includes(id)) : null;
    await onSave(paths, questions);
  };

  const toggle = (questionId: string) => {
    setPicked((current) =>
      (current ?? []).includes(questionId)
        ? (current ?? []).filter((x) => x !== questionId)
        : [...(current ?? []), questionId],
    );
  };

  return (
    <section id={id} className="questions-section scope-editor" aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`}>{m.heading}</h3>
      <p className="meta">{m.hint}</p>
      <div className="box-fields">
        <label>
          <span>{m.insideLabel}</span>
          <textarea value={inside} onChange={(e) => setInside(e.target.value)} placeholder={m.insidePlaceholder} rows={3} disabled={busy} />
        </label>
        <label>
          <span>{m.outsideLabel}</span>
          <textarea
            value={outside}
            onChange={(e) => {
              setOutside(e.target.value);
              setPicked(null);
            }}
            placeholder={m.outsidePlaceholder}
            rows={3}
            disabled={busy}
          />
        </label>
        <label>
          <span>{m.contextLabel}</span>
          <textarea value={context} onChange={(e) => setContext(e.target.value)} placeholder={m.contextPlaceholder} rows={2} disabled={busy} />
        </label>
      </div>
      {checklist ? (
        <fieldset className="scope-candidates">
          <legend className="meta">{m.candidatesTitle}</legend>
          {pool.map((q) => (
            <label key={q.id} className="seen">
              <input type="checkbox" checked={picked!.includes(q.id)} onChange={() => toggle(q.id)} disabled={busy} />
              {" "}
              <span className="question-id">{q.id}</span> {q.question}
            </label>
          ))}
        </fieldset>
      ) : null}
      <div className="actions">
        <button type="button" className="button primary" disabled={busy || (unchanged && picked === null)} onClick={() => void save()}>
          {checklist ? m.saveAndClose : m.save}
        </button>
        <button type="button" className="button" onClick={onClose}>{m.close}</button>
      </div>
    </section>
  );
}
