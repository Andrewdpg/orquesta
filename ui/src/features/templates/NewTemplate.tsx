import { errorText } from "../../lib/format";
import { Modal } from "../../ui/Modal";
import { useState, type FormEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { postTemplate, type IntentView, type Project, type TemplateKind } from "../../api";
import { useMessages } from "../../i18n";
import { labelOf } from "../chat/intents";
import { validName } from "../plan/planModel";
import { newIntentDefinition } from "./intentModel";
import { newJourneyDefinition } from "./journeyModel";

/// «New template» and «Copy as own»: the same dialog. It names the file and says what to start from (a
/// template of the project, or a new one); the engine writes it, never over an own one, and the editor opens.
export function NewTemplate({
  project,
  intents,
  from: initial,
  onClose,
  onCreated,
}: {
  project: Project;
  intents: IntentView[];
  /** The template the dialog starts from when it opens («Copy as own» chooses it). */
  from?: string;
  onClose: () => void;
  onCreated: (kind: TemplateKind, name: string) => void;
}) {
  const m = useMessages();
  const t = m.templates;
  const queryClient = useQueryClient();
  const usable = intents.filter((i) => !i.error && i.definition != null);
  const [kind, setKind] = useState<TemplateKind>("intent");
  const journeys = project.chains.filter((c) => c.definition != null);
  const [from, setFrom] = useState(initial ?? "");
  const [name, setName] = useState(initial ? `my-${initial}` : "");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  async function create(e: FormEvent) {
    e.preventDefault();
    if (saving) return;
    if (!validName(name)) return setError(t.nameInvalid);
    const source = usable.find((i) => i.name === from);
    setSaving(true);
    setError(null);
    try {
      const journey = journeys.find((c) => c.name === from);
      const definition =
        kind === "intent"
          ? source ? structuredClone(source.definition) : newIntentDefinition(name)
          : journey ? structuredClone(journey.definition) : newJourneyDefinition(usable.find((i) => i.name === "build")?.name ?? usable[0]?.name ?? "build");
      await postTemplate(project.id, { kind, name, definition, overwrite: false });
      await queryClient.invalidateQueries({ queryKey: ["intents", project.id] });
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
      onCreated(kind, name);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <Modal title={t.dialogTitle} eyebrow={project.name} closeLabel={t.close} pinned={saving} onClose={onClose}>
      <form className="modal-form" onSubmit={create}>
        <div className="field" role="radiogroup" aria-label={t.dialogTitle}>
          {(["intent", "journey"] as const).map((k) => (
            <label className="kind-choice" key={k}>
              <input type="radio" name="kind" checked={kind === k} disabled={saving || Boolean(initial)} onChange={() => { setKind(k); setFrom(""); }} />
              <span><b>{k === "intent" ? t.kindIntent : t.kindJourney}</b><small>{k === "intent" ? t.kindIntentHelp : t.kindJourneyHelp}</small></span>
            </label>
          ))}
          <small>{t.askSeparate}</small>
        </div>
        <label className="field">
          <span>{t.fileName}</span>
          <input value={name} onChange={(e) => setName(e.target.value)} autoFocus disabled={saving} />
          <small>{t.fileNameHelp}</small>
        </label>
        <label className="field">
          <span>{t.startFrom}</span>
          <select value={from} onChange={(e) => setFrom(e.target.value)} disabled={saving}>
            <option value="">{kind === "intent" ? t.startEmpty : t.newJourneyStart}</option>
            {kind === "intent"
              ? usable.map((i) => (
                  <option key={i.name} value={i.name}>{labelOf(i, m.chat.intentNames)} ({i.built_in ? t.builtIn : t.own})</option>
                ))
              : journeys.map((c) => <option key={c.name} value={c.name}>{c.name}</option>)}
          </select>
        </label>
        {error ? <p className="panel-alert">{error}</p> : null}
        <div className="modal-actions">
          <button type="button" className="button" onClick={onClose} disabled={saving}>{t.cancel}</button>
          <button type="submit" className="button primary" disabled={saving || !name}>{saving ? t.creating : t.create}</button>
        </div>
      </form>
    </Modal>
  );
}
