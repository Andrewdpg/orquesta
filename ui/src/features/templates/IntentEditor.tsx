import { errorText } from "../../lib/format";
import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { fetchIntents, postTemplate, type Project } from "../../api";
import { projectStyle } from "../../lib/color";
import type { Route } from "../../lib/routes";
import { useMessages } from "../../i18n";
import { Canvas } from "../plan/DagGraph";
import { NodeInspector } from "../plan/NodeInspector";
import { Menu } from "../../ui/Menu";
import { graphOf, usePlanGraph } from "../plan/usePlanGraph";
import type { TreeNode } from "../plan/planModel";
import { TemplateAbout } from "./TemplateAbout";
import { TemplateFrame } from "./TemplateFrame";
import {
  chainLocked, checkIntent, clearOption, conditionOf, included, intentDefinition, intentDoc, renameInNodes, shown,
  type IntentDoc, type OptionDoc,
} from "./intentModel";

/// An own intent edited with the plan editor's canvas: the steps as a graph, a panel for the picked one,
/// and, when none is picked, the template's own data. Nothing here knows the file format: it saves data
/// and the engine writes the file and says whether it passes.
export function IntentEditor({ project, index, name, readOnly, onGo }: { project: Project; index: number; name: string; readOnly: boolean; onGo: (r: Route) => void }) {
  const t = useMessages().templates;
  const intents = useQuery({ queryKey: ["intents", project.id], queryFn: () => fetchIntents(project.id), staleTime: 0 });
  const back = () => onGo({ route: "templates", project: project.id });
  const intent = intents.data?.find((i) => i.name === name);
  const doc = intent ? intentDoc(intent.definition) : null;
  if (intents.isPending) return <div className="job-screen editor-plan"><p className="grey">{t.loading}</p></div>;
  const problem = !intent ? t.missing(name) : !doc ? t.unreadable : null;
  if (problem || !intent || !doc) {
    return (
      <div className="job-screen editor-plan" style={projectStyle(index)}>
        <div className="job-main">
          <div className="crumbs"><button type="button" onClick={back}>{t.back}</button> /</div>
          <p className="notice-line">{problem}</p>
        </div>
      </div>
    );
  }
  return <Editing project={project} index={index} name={name} doc={doc} locked={readOnly || intent.built_in} builtIn={intent.built_in} back={back} />;
}

function Editing({ project, index, name, doc, locked, builtIn, back }: { project: Project; index: number; name: string; doc: IntentDoc; locked: boolean; builtIn: boolean; back: () => void }) {
  const m = useMessages();
  const t = m.templates;
  const queryClient = useQueryClient();
  const g = usePlanGraph({ project, model: "", base: ".", initial: () => doc.nodes });
  // A built-in template is written in English in the binary: it is shown with the UI's own words.
  const c = m.chat;
  const first = builtIn
    ? {
        label: c.intentNames[name] ?? doc.label,
        description: c.intentHints[name] ?? doc.description,
        options: doc.options.map((o) => ({ ...o, label: c.optionNames[o.name] ?? o.label, description: c.optionHints[o.name] ?? o.description })),
      }
    : { label: doc.label, description: doc.description, options: doc.options };
  const [meta, setMeta] = useState(first);
  const [savedMeta, setSavedMeta] = useState(() => JSON.stringify(first));
  const [view, setView] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [done, setDone] = useState(false);

  const dirty = g.dirty || JSON.stringify(meta) !== savedMeta;
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [dirty]);

  const labelOf = (option: string) => meta.options.find((o) => o.name === option)?.label || option;
  const shownNodes = useMemo(() => shown(g.nodes, view), [g.nodes, view]);
  const hidden = g.nodes.filter((n) => !included(n, view));
  const graph = useMemo(
    () =>
      graphOf(shownNodes, m.plan, {
        template: true,
        sub: (n) => {
          const c = conditionOf(n);
          const when = c.kind === "when" ? t.onlyWith(labelOf(c.option)) : c.kind === "unless" ? t.onlyWithout(labelOf(c.option)) : "";
          return [typeof n.extra.role === "string" ? n.extra.role : "", when].filter(Boolean).join(" · ");
        },
      }),
    [shownNodes, m, meta.options],
  );
  const selected = g.nodes.find((n) => n.key === g.selected);
  const selectedIndex = shownNodes.findIndex((n) => n.key === g.selected);

  const edit = (patch: Partial<typeof meta>) => { setMeta((x) => ({ ...x, ...patch })); setDone(false); };
  const withOptionsNamed = (i: number, patch: Partial<OptionDoc>) => {
    const from = meta.options[i].name;
    edit({ options: meta.options.map((o, j) => (j === i ? { ...o, ...patch } : o)) });
    if (patch.name !== undefined) {
      g.setNodes((ns) => renameInNodes(ns, from, patch.name ?? from));
      setView((v) => v.map((x) => (x === from ? (patch.name ?? from) : x)));
    }
  };
  const removeOptionAt = (i: number) => {
    const gone = meta.options[i].name;
    edit({ options: meta.options.filter((_, j) => j !== i) });
    g.setNodes((ns) => clearOption(ns, gone));
    setView((v) => v.filter((x) => x !== gone));
  };
  const toggleView = (option: string, on: boolean) => {
    setView((v) => (on ? [...v.filter((x) => x !== option), option] : v.filter((x) => x !== option)));
    g.setSelected("");
  };
  /// A hidden step comes into view by turning the option it depends on to what includes it.
  const reveal = (n: TreeNode) => {
    const c = conditionOf(n);
    if (c.kind !== "always") toggleView(c.option, c.kind === "when");
  };

  const current = (): IntentDoc => ({ ...doc, ...meta, nodes: g.nodes });
  async function save() {
    const reason = checkIntent(current());
    if (reason) return setError(reason);
    setSaving(true);
    setError(null);
    try {
      await postTemplate(project.id, { kind: "intent", name, definition: intentDefinition(current()), overwrite: true });
      g.setSaved(JSON.stringify(g.nodes));
      setSavedMeta(JSON.stringify(meta));
      setDone(true);
      await queryClient.invalidateQueries({ queryKey: ["intents", project.id] });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }
  const discard = () => {
    g.setNodes(doc.nodes);
    g.setSelected("");
    setMeta(first);
    setError(null);
    setDone(false);
  };
  const leave = () => {
    if (!dirty || window.confirm(t.leaveAsk)) back();
  };
  const patch = (key: string, p: Partial<TreeNode>) => { g.applyChange(key, p); setDone(false); };

  const culprit = error ? g.nodes.find((n) => error.includes(`«${n.name}»`) || error.includes(`\`${n.name}\``)) : undefined;
  const ready = !error && dirty && !checkIntent(current());
  const footer = error
    ? { kind: "error" as const, text: <><b>{t.notSaved}</b> {error} <span>{t.fileUntouched}</span></>, goTo: culprit ? () => g.setSelected(culprit.key) : undefined }
    : ready
      ? { kind: "ok" as const, text: <><b>{t.canSave}</b> <span>{t.intentSummary(g.nodes.length, meta.options.length)}</span></> }
      : null;

  return (
    <TemplateFrame
      style={projectStyle(index)}
      title={meta.label || name}
      badge={builtIn ? t.builtInIntent : t.ownIntent}
      status={dirty ? t.unsaved : done ? t.saved : ""}
      onBack={leave}
      actions={
        <>
          {!locked ? (
            <Menu text={m.plan.addStep} labelText={m.plan.addStepLabel}>
              <button type="button" role="menuitem" onClick={g.addAgent}>{m.plan.agentStep}</button>
              <button type="button" role="menuitem" onClick={g.addApproval}>{m.plan.yourApproval}</button>
            </Menu>
          ) : null}
          {!locked ? <button type="button" className="btn" onClick={discard} disabled={!dirty || saving}>{t.discard}</button> : null}
          {!locked ? <button type="button" className="button primary" onClick={() => void save()} disabled={!dirty || saving}>{saving ? t.saving : t.save}</button> : null}
        </>
      }
      about={
        <TemplateAbout
          label={meta.label}
          description={meta.description}
          file={`.orquesta/intents/${name}.yaml`}
          options={meta.options}
          disabled={locked || saving}
          onLabel={(label) => edit({ label })}
          onDescription={(description) => edit({ description })}
          onOption={withOptionsNamed}
          onAddOption={() => edit({ options: [...meta.options, { name: `option-${meta.options.length + 1}`, label: t.optionNumber(meta.options.length + 1), description: "" }] })}
          onRemoveOption={removeOptionAt}
        />
      }
      side={
        selected ? (
          <NodeInspector
            key={selected.key}
            node={selected}
            nodes={g.nodes}
            isBlocked={locked || saving}
            files={g.files}
            template={{ options: meta.options, locked: chainLocked(g.nodes) }}
            onPatch={(p) => patch(selected.key, p)}
            onDelete={() => g.erase(selected.key)}
            onConnect={() => g.setConnecting(selected.key)}
          />
        ) : null
      }
      sideLabel={m.plan.chosenStep}
      sideTitle={t.editingStep}
      onCloseSide={() => g.setSelected("")}
      footer={footer}
    >
      {builtIn ? <p className="notice-line">{t.builtInNote}</p> : null}
      {g.connecting ? (
        <p className="notice-line connecting">
          {m.plan.pickNext(g.nodes.find((n) => n.key === g.connecting)?.name ?? "")}{" "}
          <button type="button" className="link" onClick={() => g.setConnecting(null)}>{m.plan.cancel}</button>
        </p>
      ) : null}
      {meta.options.length ? (
        <div className="intent-view" role="group" aria-label={t.viewWith}>
          <span>{t.viewWith}</span>
          {meta.options.map((o) => (
            <label className="review-check" key={o.name}>
              <input type="checkbox" checked={view.includes(o.name)} onChange={(e) => toggleView(o.name, e.target.checked)} /> {o.label || o.name}
            </label>
          ))}
        </div>
      ) : null}
      <div className="editing">
        {shownNodes.length ? (
          <Canvas nodes={graph.items.map((n) => (n.itemKey === culprit?.key ? { ...n, visual: "broken" as const } : n))} waves={graph.waves} dependencies={graph.dependencies} selected={selectedIndex >= 0 ? selectedIndex : null} onSelect={(i) => g.choose(i, shownNodes)} legend={false} connect={locked || saving || chainLocked(g.nodes) ? undefined : { onLink: g.link, onUnlink: g.unlink, canUnlink: (from, to) => !(g.nodes.find((n) => n.key === to)?.kind === "gate" && g.nodes.find((n) => n.key === to)?.approves === from) }} />
        ) : (
          <div className="canvas"><p className="grey canvas-loading">{m.plan.emptyPlan}</p></div>
        )}
      </div>
      {hidden.length ? (
        <p className="intent-hidden grey">
          {t.otherSteps}{" "}
          {hidden.map((n) => {
            const c = conditionOf(n);
            return (
              <button type="button" className="chip-step" key={n.key} onClick={() => reveal(n)}>
                {n.name} · {c.kind === "when" ? t.onlyWith(labelOf(c.option)) : c.kind === "unless" ? t.onlyWithout(labelOf(c.option)) : ""}
              </button>
            );
          })}
        </p>
      ) : null}
      {chainLocked(g.nodes) ? <p className="grey">{t.orderNote}</p> : null}
    </TemplateFrame>
  );
}
