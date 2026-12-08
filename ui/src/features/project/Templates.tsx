import { errorText } from "../../lib/format";
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { deleteTemplate, fetchIntents, type IntentView, type Project } from "../../api";
import { projectStyle } from "../../lib/color";
import type { Route } from "../../lib/routes";
import { useMessages } from "../../i18n";
import { labelOf, stepsFor } from "../chat/intents";
import { NewChain } from "./NewChain";
import { NewTemplate } from "../templates/NewTemplate";

type Selected = { kind: "intent" | "journey"; name: string };

/// The intents and the journeys the project can use, built-in and its own, with the reason of those that cannot
/// be used and the YAML of each. An own intent is edited in the page, and a built-in one is copied as own first.
export function Templates({
  project,
  index,
  readOnly,
  onGo,
}: {
  project: Project;
  index: number;
  readOnly: boolean;
  onGo: (r: Route) => void;
}) {
  const m = useMessages();
  const t = m.project;
  const intents = useQuery({ queryKey: ["intents", project.id], queryFn: () => fetchIntents(project.id), staleTime: 30_000 });
  const queryClient = useQueryClient();
  const [selected, setSelected] = useState<Selected | null>(null);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [creating, setCreating] = useState<string | null>(null);
  /** The dialog of a new template: `""` starts from a new one, a name starts from that template. */
  const [newOne, setNewOne] = useState<string | null>(null);
  // Nothing picked yet: the detail shows the first intent instead of an empty half screen.
  const shown: Selected | null = selected ?? (intents.data?.[0] ? { kind: "intent", name: intents.data[0].name } : null);
  const intent = shown?.kind === "intent" ? intents.data?.find((i) => i.name === shown.name) : undefined;
  const journey = shown?.kind === "journey" ? project.chains.find((c) => c.name === shown.name) : undefined;
  const source = intent?.source ?? journey?.source ?? "";
  const error = intent?.error ?? journey?.error ?? null;

  const remove = async (kind: Selected["kind"], name: string) => {
    if (!window.confirm(m.templates.deleteAsk(name))) return;
    setDeleteError(null);
    try {
      await deleteTemplate(project.id, kind, name);
      setSelected(null);
      await queryClient.invalidateQueries({ queryKey: ["intents", project.id] });
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    } catch (e) {
      setDeleteError(errorText(e));
    }
  };

  const journeyChain = (jobs: { intent: string }[]) =>
    jobs.map((j) => { const i = intents.data?.find((x) => x.name === j.intent); return i ? labelOf(i, m.chat.intentNames) : j.intent; }).join(" → ");
  /// The plan as a line of step kinds (the default one, without the steps an option adds), then what it requires.
  const intentLine = (i: IntentView) => {
    const chain = stepsFor(i, []).map((s) => t.stepKinds[s.kind] ?? s.kind).join(" → ");
    return i.requires ? `${chain} · ${t.requiresTests}` : chain;
  };

  const item = (kind: Selected["kind"], name: string, title: string, sub: string, bad: string | null, tag: string) => (
    <button
      key={`${kind}/${name}`}
      type="button"
      className={`template-item${shown?.kind === kind && shown.name === name ? " on" : ""}`}
      onClick={() => { setDeleteError(null); setSelected({ kind, name }); }}
    >
      <span className="template-title">{title}<span className="template-tag">{tag}</span></span>
      <span className="template-sub">{sub}</span>
      {bad ? <span className="template-bad">{t.templateInvalid}</span> : null}
    </button>
  );

  return (
    <div className="home project" style={projectStyle(index)}>
      <div className="home-col templates">
        <div className="head">
          <span className="pt grande" aria-hidden="true" />
          <h1>{t.templates}</h1>
          {!readOnly ? <button type="button" className="button primary templates-new" onClick={() => setNewOne("")}>{m.templates.newTemplate}</button> : null}
          <button type="button" className="button" onClick={() => onGo({ route: "project", project: project.id })}>{project.name}</button>
        </div>
        <p className="sub">{t.templatesHint}</p>
        <div className="templates-body">
          <div className="templates-lists">
            <h2>{t.intentsHeading}</h2>
            {(intents.data ?? []).map((i) =>
              item("intent", i.name, labelOf(i, m.chat.intentNames), i.error ? i.error : intentLine(i), i.error, i.built_in ? t.builtIn : t.own),
            )}
            <h2>{t.journeysHeading}</h2>
            {project.chains.length ? (
              project.chains.map((c) =>
                item("journey", c.name, c.name, c.error ? c.error : journeyChain(c.jobs), c.error, t.own),
              )
            ) : (
              <p className="grey">{t.noJourneys}</p>
            )}
          </div>
          <div className="templates-detail">
            {shown ? (
              <>
                <div className="templates-detail-head">
                  <strong>{intent ? labelOf(intent, m.chat.intentNames) : shown.name}</strong>
                  {intent ? <span className="template-meta">{intent.built_in ? t.builtIn : t.own}{intent.built_in ? (m.chat.intentHints[intent.name] ? ` · ${m.chat.intentHints[intent.name]}` : "") : intent.description ? ` · ${intent.description}` : ""}</span> : null}
                  {!readOnly && intent ? (
                    intent.built_in ? (
                      <button type="button" className="button" onClick={() => setNewOne(intent.name)}>{m.templates.copyAsOwn}</button>
                    ) : intent.definition != null ? (
                      <button type="button" className="button primary" onClick={() => onGo({ route: "template", project: project.id, kind: "intent", name: intent.name })}>{m.templates.edit}</button>
                    ) : null
                  ) : null}
                  {!readOnly && journey && journey.definition != null ? (
                    <button type="button" className="button primary" onClick={() => onGo({ route: "template", project: project.id, kind: "journey", name: journey.name })}>{m.templates.edit}</button>
                  ) : null}
                  {!readOnly && ((intent && !intent.built_in) || journey) ? (
                    <button type="button" className="button" onClick={() => void remove(shown.kind, shown.name)}>{m.templates.delete}</button>
                  ) : null}
                  {!readOnly && journey && !journey.error ? (
                    <button type="button" className="button" onClick={() => setCreating(journey.name)}>{t.useJourney}</button>
                  ) : null}
                </div>
                {deleteError ? <p className="panel-alert">{deleteError}</p> : null}
                {error ? <p className="panel-alert">{t.chainInvalid(error)}</p> : null}
                {source ? <pre className="template-source">{source}</pre> : null}
              </>
            ) : (
              <p className="grey">{t.pickTemplate}</p>
            )}
          </div>
        </div>
      </div>
      {newOne != null ? (
        <NewTemplate
          project={project}
          intents={intents.data ?? []}
          from={newOne || undefined}
          onClose={() => setNewOne(null)}
          onCreated={(kind, name) => { setNewOne(null); onGo({ route: "template", project: project.id, kind, name }); }}
        />
      ) : null}
      {creating ? (
        <NewChain
          project={project}
          template={creating}
          onClose={() => setCreating(null)}
          onCreated={(id) => { setCreating(null); onGo({ route: "project", project: id }); }}
        />
      ) : null}
    </div>
  );
}
