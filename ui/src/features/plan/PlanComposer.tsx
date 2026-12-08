import { errorText } from "../../lib/format";
import { useEffect, useState, type ReactNode } from "react";
import type { CombinationStep, ModelAudit, Project } from "../../api";
import { projectStyle } from "../../lib/color";
import { Canvas } from "./DagGraph";
import { NodeInspector } from "./NodeInspector";
import { Menu } from "../../ui/Menu";
import { useMessages } from "../../i18n";
import { usePlanGraph } from "./usePlanGraph";
import { nodesFrom, defaultPlan, serialize, sync, validate, type TreeNode } from "./planModel";

export type PlanMode = "new" | "editable" | "read-only";

/// The plan editor inside the task screen: the editable graph in the center, the selected node in
/// the right panel and, below, the bar that applies (the decision bar if the plan already exists).
export function PlanComposer({
  project,
  index,
  planId,
  base,
  model,
  initialSteps,
  audit,
  blockedItems = [],
  mode,
  status,
  meta,
  notices,
  context,
  menu,
  bar,
  back,
  onGoProject,
  onDirtyChange,
  onSave,
}: {
  project: Project;
  index: number;
  planId: string;
  base: string;
  model: string;
  initialSteps?: CombinationStep[] | null;
  audit?: ModelAudit | null;
  /** Steps that already ran: they are shown fixed and cannot be changed. */
  blockedItems?: string[];
  mode: PlanMode;
  /** The state of the plan as a pill next to the name. */
  status?: string;
  meta: string;
  notices?: ReactNode;
  /** The right panel when no step is selected. */
  context?: ReactNode;
  menu?: ReactNode;
  bar?: ReactNode;
  back?: { text: string; onClick: () => void };
  onGoProject: () => void;
  onDirtyChange?: (dirty: boolean) => void;
  onSave: (combination: string) => Promise<unknown>;
}) {
  const m = useMessages().plan;
  const {
    nodes, setNodes, saved, setSaved, selected, setSelected, connecting, setConnecting, files, dirty,
    addAgent, addApproval, applyChange, erase, choose, link, unlink, graph,
  } = usePlanGraph({
    project,
    model,
    base,
    audit,
    initial: () => (initialSteps?.length ? nodesFrom(initialSteps, model) : defaultPlan(model, base)),
  });
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const next = sync(nodes, saved, initialSteps, model);
    if (!next) return;
    setNodes(next);
    setSaved(JSON.stringify(next));
  }, [initialSteps, saved, model, nodes, setNodes, setSaved]);

  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);

  const isBlocked = mode === "read-only" || saving;
  const fixed = (n: TreeNode) => blockedItems.includes(n.name);

  const save = async () => {
    const e = validate(nodes);
    if (e) {
      setError(e);
      return;
    }
    setError(null);
    setSaving(true);
    try {
      await onSave(serialize(nodes));
      setSaved(JSON.stringify(nodes));
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSaving(false);
    }
  };

  const sel = nodes.find((n) => n.key === selected);
  const nameOf = (key: string | null) => nodes.find((n) => n.key === key)?.name ?? "";

  return (
    <div className="job-screen editor-plan" style={projectStyle(index)}>
      <div className="job-main">
        <div className="crumbs">
          <button type="button" onClick={onGoProject}>← {project.name}</button>
        </div>
        <div className="head-title">
          <h1>{planId}</h1>
          {status ? <span className="pill attention">{status}</span> : null}
          {dirty ? <span className="meta-inline">· {m.unsaved}</span> : null}
          <div className="act">
            {menu}
            {back ? (
              <button type="button" className="btn" onClick={back.onClick}>{back.text}</button>
            ) : null}
            {!isBlocked ? (
              <Menu text={m.addStep} labelText={m.addStepLabel}>
                <button type="button" role="menuitem" onClick={addAgent}>{m.agentStep}</button>
                <button type="button" role="menuitem" onClick={addApproval}>{m.yourApproval}</button>
              </Menu>
            ) : null}
            {mode === "editable" && !isBlocked ? (
              <button type="button" className="button primary" onClick={() => void save()} disabled={!dirty || saving}>
                {saving ? m.saving : m.savePlan}
              </button>
            ) : null}
          </div>
        </div>
        {meta ? <p className="meta">{meta}</p> : null}
        {notices}
        {error ? <p className="notice-line">{error}</p> : null}

        {connecting ? (
          <p className="notice-line connecting">
            {m.pickNext(nameOf(connecting))}{" "}
            <button type="button" className="link" onClick={() => setConnecting(null)}>{m.cancel}</button>
          </p>
        ) : null}

        <div className="editing">
          {nodes.length ? (
            <Canvas nodes={graph.items} waves={graph.waves} dependencies={graph.dependencies} selected={sel ? nodes.indexOf(sel) : null} onSelect={choose} legend={false} connect={isBlocked ? undefined : { onLink: link, onUnlink: unlink, canUnlink: (from, to) => !(nodes.find((n) => n.key === to)?.kind === "gate" && nodes.find((n) => n.key === to)?.approves === from) }} />
          ) : (
            <div className="canvas"><p className="grey canvas-loading">{m.emptyPlan}</p></div>
          )}
        </div>

        {nodes.length ? (
          <p className="meta plan-summary"><b>{m.stepsSummary(nodes.length, Math.max(...graph.waves.map((w) => w.length)))}</b></p>
        ) : null}

        {mode === "new" ? (
          <div className="decision">
            <div className="decision-row">
              <div className="decision-text">
                <div className="x">{m.buildPlan}</div>
                <div className="y">{m.proposalNote}</div>
              </div>
              <div className="decision-buttons">
                <div className="option">
                  <button type="button" className="button primary" onClick={() => void save()} disabled={saving}>
                    {saving ? m.creating : m.createPlan}
                  </button>
                </div>
              </div>
            </div>
          </div>
        ) : (
          bar
        )}
      </div>

      <aside className="panel" aria-label={sel ? m.chosenStep : m.aboutPlan}>
        {sel ? (
          <>
            <div className="panel-head">
              <span />
              <button type="button" className="close" aria-label={m.closePanel} onClick={() => setSelected("")}>×</button>
            </div>
            <NodeInspector
              key={sel.key}
              node={sel}
              nodes={nodes}
              isBlocked={isBlocked || fixed(sel)}
              files={files}
              onPatch={(patch) => applyChange(sel.key, patch)}
              onDelete={() => erase(sel.key)}
              onConnect={() => setConnecting(sel.key)}
            />
          </>
        ) : (
          (context ?? <p className="grey">{m.pickStepHint}</p>)
        )}
      </aside>
    </div>
  );
}
