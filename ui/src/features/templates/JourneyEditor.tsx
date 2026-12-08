import { errorText } from "../../lib/format";
import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { fetchIntents, postTemplate, type IntentView, type Project } from "../../api";
import { projectStyle } from "../../lib/color";
import type { Route } from "../../lib/routes";
import { useMessages } from "../../i18n";
import { Canvas, type TreeNode as CanvasNode } from "../plan/DagGraph";
import { labelOf } from "../chat/intents";
import { TemplateAbout } from "./TemplateAbout";
import { TemplateFrame } from "./TemplateFrame";
import { checkJourney, descendants, journeyDefinition, journeyDoc, ordered, type JobDoc, type JourneyDoc } from "./journeyModel";

/// An own journey edited as a graph: each node is a job (it is reviewed and approved on its own), and
/// «Starts from» says which jobs it follows, so a journey may branch. The steps inside a job are those of
/// its intent: they are edited in the intent, not here.
export function JourneyEditor({ project, index, name, readOnly, onGo }: { project: Project; index: number; name: string; readOnly: boolean; onGo: (r: Route) => void }) {
  const t = useMessages().templates;
  const intents = useQuery({ queryKey: ["intents", project.id], queryFn: () => fetchIntents(project.id), staleTime: 30_000 });
  const back = () => onGo({ route: "templates", project: project.id });
  const chain = project.chains.find((c) => c.name === name);
  const doc = chain ? journeyDoc(chain.definition) : null;
  if (!chain || !doc || !intents.data) {
    return (
      <div className="job-screen editor-plan" style={projectStyle(index)}>
        <div className="job-main">
          <div className="crumbs"><button type="button" onClick={back}>{t.back}</button> /</div>
          <p className="notice-line">{!chain ? t.missing(name) : !doc ? t.unreadable : t.loading}</p>
        </div>
      </div>
    );
  }
  return <Editing project={project} index={index} name={name} doc={doc} intents={intents.data} locked={readOnly} back={back} />;
}

function Editing({ project, index, name, doc, intents, locked, back }: { project: Project; index: number; name: string; doc: JourneyDoc; intents: IntentView[]; locked: boolean; back: () => void }) {
  const m = useMessages();
  const t = m.templates;
  const queryClient = useQueryClient();
  const [now, setNow] = useState(doc);
  const [saved, setSaved] = useState(() => JSON.stringify(doc));
  const [selected, setSelected] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [done, setDone] = useState(false);
  const dirty = JSON.stringify(now) !== saved;
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);

  const usable = intents.filter((i) => !i.error);
  const intentName = (id: string) => { const i = usable.find((x) => x.name === id); return i ? labelOf(i, m.chat.intentNames) : id; };
  const shown = useMemo(() => ordered(now.jobs), [now.jobs]);
  const graph = useMemo(() => {
    const level = new Map<string, number>();
    for (const j of shown) level.set(j.key, Math.max(-1, ...j.after.map((k) => level.get(k) ?? -1)) + 1);
    const waves: string[][] = [];
    for (const j of shown) (waves[level.get(j.key) ?? 0] ??= []).push(j.key);
    const items: CanvasNode[] = shown.map((j, i) => ({ itemKey: j.key, index: i, title: j.name || m.plan.unnamed, sub: intentName(j.intent), visual: "pending", gate: false, points: [] }));
    const dependencies = Object.fromEntries(shown.map((j) => [j.key, j.after]));
    return { items, waves, dependencies };
  }, [shown, intents]);
  const job = now.jobs.find((j) => j.key === selected);

  const edit = (jobs: JobDoc[]) => { setNow((d) => ({ ...d, jobs })); setDone(false); };
  const patch = (key: string, p: Partial<JobDoc>) => edit(now.jobs.map((j) => (j.key === key ? { ...j, ...p } : j)));
  const add = () => {
    const n = now.jobs.length + 1;
    const last = shown[shown.length - 1];
    const key = `n${Date.now()}`;
    edit([...now.jobs, { key, name: `job-${n}`, intent: usable.find((i) => i.name === "build")?.name ?? usable[0]?.name ?? "", task: "", options: [], after: last ? [last.key] : [] }]);
    setSelected(key);
  };
  // Drag from one job to another: «to» follows «from». Refused if it would close a loop (from would then come from to).
  const reaches = (start: string, goal: string, seen = new Set<string>()): boolean =>
    start === goal || (!seen.has(start) && seen.add(start) !== null && (now.jobs.find((j) => j.key === start)?.after ?? []).some((k) => reaches(k, goal, seen)));
  const link = (from: string, to: string) => {
    const dest = now.jobs.find((j) => j.key === to);
    if (!dest || dest.after.includes(from) || reaches(from, to)) return;
    patch(to, { after: [...dest.after, from] });
  };
  const unlink = (from: string, to: string) => patch(to, { after: (now.jobs.find((j) => j.key === to)?.after ?? []).filter((k) => k !== from) });
  const remove = (key: string) => {
    edit(now.jobs.filter((j) => j.key !== key).map((j) => ({ ...j, after: j.after.filter((k) => k !== key) })));
    setSelected("");
  };
  async function save() {
    const reason = checkJourney(now);
    if (reason) return setError(reason);
    setSaving(true);
    setError(null);
    try {
      await postTemplate(project.id, { kind: "journey", name, definition: journeyDefinition(now), overwrite: true });
      setSaved(JSON.stringify(now));
      setDone(true);
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }
  const leave = () => { if (!dirty || window.confirm(t.leaveAsk)) back(); };

  const culprit = error ? now.jobs.find((j) => error.includes(`«${j.name}»`)) : undefined;
  const ready = !error && dirty && !checkJourney(now);
  const footer = error
    ? { kind: "error" as const, text: <><b>{t.notSaved}</b> {error} <span>{t.fileUntouched}</span></>, goTo: culprit ? () => setSelected(culprit.key) : undefined }
    : ready
      ? { kind: "ok" as const, text: <><b>{t.canSave}</b> <span>{t.journeySummary(now.jobs.length, graph.waves.at(-1)?.length ?? 0)}</span></> }
      : null;

  return (
    <TemplateFrame
      style={projectStyle(index)}
      title={name}
      badge={t.ownJourney}
      status={dirty ? t.unsaved : done ? t.saved : ""}
      onBack={leave}
      actions={
        <>
          {!locked ? <button type="button" className="btn" onClick={add}>{t.addJob}</button> : null}
          {!locked ? <button type="button" className="btn" onClick={() => { setNow(doc); setSelected(""); setError(null); setDone(false); }} disabled={!dirty || saving}>{t.discard}</button> : null}
          {!locked ? <button type="button" className="button primary" onClick={() => void save()} disabled={!dirty || saving}>{saving ? t.saving : t.save}</button> : null}
        </>
      }
      about={<TemplateAbout description={now.description} file={`.orquesta/chains/${name}.yaml`} disabled={locked || saving} onDescription={(description) => { setNow((d) => ({ ...d, description })); setDone(false); }} />}
      side={job ? <JobPanel job={job} jobs={now.jobs} intents={usable} intentName={intentName} disabled={locked || saving} onPatch={(p) => patch(job.key, p)} onRemove={() => remove(job.key)} /> : null}
      sideLabel={t.jobSelected}
      sideTitle={t.editingJob}
      onCloseSide={() => setSelected("")}
      footer={footer}
    >
      <div className="editing">
        <Canvas nodes={graph.items.map((n) => (n.itemKey === culprit?.key ? { ...n, visual: "broken" as const } : n))} waves={graph.waves} dependencies={graph.dependencies} selected={job ? shown.findIndex((j) => j.key === job.key) : null} onSelect={(i) => setSelected(shown[i]?.key ?? "")} legend={false} connect={locked || saving ? undefined : { onLink: link, onUnlink: unlink }} />
      </div>
    </TemplateFrame>
  );
}

function JobPanel({ job, jobs, intents, intentName, disabled, onPatch, onRemove }: { job: JobDoc; jobs: JobDoc[]; intents: IntentView[]; intentName: (n: string) => string; disabled: boolean; onPatch: (p: Partial<JobDoc>) => void; onRemove: () => void }) {
  const m = useMessages();
  const t = m.templates;
  const intent = intents.find((i) => i.name === job.intent);
  const options = intent?.options ?? [];
  const optionName = (o: { name: string; label: string }) => labelOf({ ...o, built_in: intent?.built_in }, m.chat.optionNames) || o.name;
  const blocked = descendants(jobs, job.key);
  const others = jobs.filter((j) => j.key !== job.key && !blocked.has(j.key));
  const toggle = (key: string, on: boolean) => onPatch({ after: on ? [...job.after, key] : job.after.filter((k) => k !== key) });
  return (
    <div className="setting-form insp">
      <h3>{job.name}</h3>
      <label className="field"><span>{t.jobName}</span><input value={job.name} onChange={(e) => onPatch({ name: e.target.value })} disabled={disabled} /></label>
      <label className="field">
        <span>{t.jobIntent}</span>
        <select value={job.intent} onChange={(e) => onPatch({ intent: e.target.value, options: [] })} disabled={disabled}>
          {!intents.some((i) => i.name === job.intent) ? <option value={job.intent}>{job.intent}</option> : null}
          {intents.map((i) => <option key={i.name} value={i.name}>{intentName(i.name)}</option>)}
        </select>
      </label>
      <label className="field"><span>{t.jobTask}</span><textarea rows={3} value={job.task} onChange={(e) => onPatch({ task: e.target.value })} disabled={disabled} /><small>{t.jobTaskHelp}</small></label>
      {options.length ? (
        <div className="field">
          <span>{t.jobOptions}</span>
          {options.map((o) => (
            <label className="review-check" key={o.name}>
              <input type="checkbox" checked={job.options.includes(o.name)} disabled={disabled} onChange={(e) => onPatch({ options: e.target.checked ? [...job.options, o.name] : job.options.filter((x) => x !== o.name) })} /> {optionName(o)}
            </label>
          ))}
        </div>
      ) : null}
      <div className="field">
        <span>{t.comesFrom}</span>
        {others.length ? others.map((j) => (
          <label className="review-check" key={j.key}>
            <input type="checkbox" checked={job.after.includes(j.key)} disabled={disabled} onChange={(e) => toggle(j.key, e.target.checked)} /> {j.name}
          </label>
        )) : null}
        {!job.after.length ? <small>{t.comesFromNone}</small> : null}
        <small>{t.comesFromHelp}</small>
      </div>
      {!disabled ? <button type="button" className="button broken" onClick={onRemove}>{t.removeJob}</button> : null}
    </div>
  );
}
