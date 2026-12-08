import { useState, type ReactNode } from "react";
import type { AreaFindings, RepoChange, RunDetail, Map, MapEditing, CombinationStep, Row } from "../../api";
import { linesOfStep } from "./changes";
import { fileName } from "../../lib/format";
import { groupKey, groupSessions } from "./steps";
import { visibleFiles, type VisibleFile } from "./artifacts";
import { Journey, PromptView, TraceView, type TurnView } from "../chat/Chat";
import type { TreeNode } from "../plan/DagGraph";
import { runsOfNode } from "../plan/graph";
import { StepView } from "./StepView";
import { Drawer } from "../../ui/Drawer";
import { useMessages } from "../../i18n";
import { isScopeEmpty, scopeChipLabel, type ScopeFields } from "./scopeText";

/// The files a step left, grouped by their kind. The full task is in the files panel.
function stepFiles(p: CombinationStep | null, steps: CombinationStep[], files: VisibleFile[]): VisibleFile[] {
  const visible = visibleFiles(files);
  if (!p) return [];
  if (p.approves) return stepFiles(steps.find((x) => x.name === p.approves) ?? null, steps, files);
  if (p.researches) return visible.filter((a) => a.area && a.path.includes("research/"));
  if (p.map_divergence?.length || p.divergence?.length) return visible.filter((a) => a.path.includes("divergence"));
  if (p.proposes_structure || p.name.includes("structure")) return visible.filter((a) => fileName(a.path) === "structure.yaml");
  if (p.proposes_map || p.name.includes("map")) return visible.filter((a) => fileName(a.path) === "map.yaml");
  if (p.shape === "review" || p.name.startsWith("review")) return visible.filter((a) => /review/i.test(a.path));
  if (p.deliverable || p.name.startsWith("write") || p.name.startsWith("fix")) {
    return visible.filter((a) => a.area && !a.path.includes("research/"));
  }
  return [];
}

export function StepPanel({
  projectId,
  job,
  steps,
  map,
  mapEdit,
  mapConfirm,
  mapDigest,
  findings,
  parallel,
  runs,
  files,
  changes,
  node,
  total,
  session,
  onSession,
  onViewFile,
  onActivity,
  onDismiss,
  extra = null,
  scope,
  onOpenScope,
}: {
  projectId: string;
  job: Row;
  steps: CombinationStep[];
  map: Map | null;
  /** Whether the map can be changed now: before its approval, after it with nothing running, or not. */
  mapEdit: MapEditing;
  /** The areas whose agent the policy asks the person to confirm. */
  mapConfirm: string[];
  /** The fingerprint of the map being edited, sent back with each edit. */
  mapDigest: string;
  /** What each researched area found. */
  findings: AreaFindings[];
  /** How many agents a fan-out runs at once; null if it could not be read. */
  parallel: number | null;
  runs: RunDetail[];
  files: VisibleFile[];
  /** The job's changes: the lines a step added and took come from them. */
  changes: RepoChange[];
  node: TreeNode;
  total: number;
  session: string | null;
  onSession: (itemKey: string | null) => void;
  onViewFile: (a: VisibleFile) => void;
  onActivity?: () => void;
  onDismiss: () => void;
  /** What the task adds to the selected step, such as its questions. */
  extra?: ReactNode;
  /** The job's scope: a chip shows it and opens the editor in the job header. */
  scope: ScopeFields;
  onOpenScope: () => void;
}) {
  // "View exact prompt" and "View trail" change what this same panel shows; nothing opens on top.
  const [route, setRoute] = useState<TurnView | null>(null);
  const m = useMessages().job;
  const step = steps[node.index] ?? null;
  const ofStep = step && !step.approves ? runsOfNode(step, runs, map) : [];
  const groups = groupSessions(ofStep);
  const group = groups.find((g) => groupKey(g) === session) ?? null;
  const turnSteps = step ? [step] : [];
  // The map is shown in the step that proposes it and in the one that approves it.
  const researcher = steps.find((x) => x.researches);
  const proposesMap = Boolean(step && (step.proposes_map || step.researches || steps.find((x) => x.name === step.approves)?.proposes_map));
  // What already ran is not changed by another agent; only the areas that have not started are.
  const researched = researcher
    ? groupSessions(runsOfNode(researcher, runs, map)).flatMap((g) => (g.info.area ? [g.info.area] : []))
    : [];
  const defaultAgent = [researcher?.harness, researcher?.model].filter(Boolean).join(" · ");

  return (
    <aside className="panel" aria-label={m.stepPanelAria}>
      <div className="panel-head">
        <span />
        <button type="button" className="close" aria-label={m.closePanel} onClick={onDismiss}>×</button>
      </div>
      <div className="panel-scroll">
      {isScopeEmpty(scope) ? null : (
        <button type="button" className="chip" title={m.scope.stepLink} onClick={onOpenScope}>
          {scopeChipLabel(scope, m.scope)}
        </button>
      )}
      {(
        <StepView
          job={job}
          step={step}
          index={node.index}
          total={total}
          visual={node.visual}
          points={node.points}
          groups={groups}
          map={map}
          mapStep={proposesMap ? { projectId, edit: mapEdit, defaultAgent, confirm: mapConfirm, digest: mapDigest, researched, findings, parallel } : null}
          stepFilesOf={stepFiles(step, steps, files)}
          lines={step ? linesOfStep(changes, step.name) : null}
          session={session}
          onSelectSession={onSession}
          onViewFile={onViewFile}
          onActivity={onActivity}
          journey={
            group ? (
              <Journey group={group} steps={turnSteps} job={job} files={files} map={map} findings={findings} onViewFile={onViewFile} onVista={setRoute} />
            ) : null
          }
        />
      )}
      {extra}
      </div>
      {route ? (
        <Drawer title={route.kind === "prompt" ? m.viewPrompt : m.viewTrace} closeLabel={m.closePanel} onClose={() => setRoute(null)}>
          {route.kind === "prompt" ? <PromptView c={route.run} steps={turnSteps} job={job} /> : <TraceView c={route.run} projectId={projectId} job={job} files={files} onViewFile={onViewFile} />}
        </Drawer>
      ) : null}
    </aside>
  );
}
