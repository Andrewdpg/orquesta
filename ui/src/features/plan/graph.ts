import type {
  Activity,
  RunDetail,
  GrowthRecord,
  DagStateView,
  Graph as PlanGraph,
  Map,
  CombinationStep,
  StepWithRequest,
  Row,
} from "../../api";
import { msg } from "../../i18n/index.ts";
import { runsOfStep, stepState, type StepState } from "../job/steps.ts";
import { nodePoints, type Point } from "../job/points.ts";
import { humanModel } from "../job/voice.ts";
import type { TreeNode, Visual } from "./DagGraph";

export function stepTitle(p: CombinationStep): string {
  const m = msg().plan;
  if (p.approves) return m.yourApproval;
  if (p.map_divergence?.length || p.divergence?.length) return m.divergence;
  if (p.researches) return m.investigation;
  if (p.proposes_map) return m.researchMap;
  if (p.proposes_structure) return m.structure;
  if (p.deliverable || p.name.startsWith("write")) return m.authorWrites;
  if (p.shape === "review" || p.name.startsWith("review")) return m.review;
  if (p.name.startsWith("fix")) return m.fix;
  if (p.name === "author") return m.authorStep;
  const t = p.name.replaceAll("-", " ");
  return t[0].toUpperCase() + t.slice(1);
}

export function stepMeta(p: CombinationStep): string {
  const m = msg().plan;
  if (p.approves) return m.beforeGoingOn;
  return [p.session === "author" ? m.authorSession : p.session === "new" ? m.newSession : null, p.model ? humanModel(p.model) : null].filter(Boolean).join(" · ");
}

/// The growth a step added, to show who asked for it and why. It looks at the last request
/// that names it: a pending item may have been applied since.
export function requestedBy(step: CombinationStep | string, growths: GrowthRecord[]): GrowthRecord | null {
  const name = typeof step === "string" ? step : step.name;
  return (
    [...growths]
      .reverse()
      .find((c) => (c.outcome === "applied" || c.outcome === "pending") && c.steps.includes(name)) ?? null
  );
}

/// The runs that count as the step's subagents: during research, only those in areas of the current map.
export function runsOfNode(p: CombinationStep, runs: RunDetail[], map: Map | null): RunDetail[] {
  const of = runsOfStep(p, runs);
  if (!p.researches || !map) return of;
  const areas = new Set(map.areas.map((a) => a.name));
  return of.filter((c) => areas.has((c.role === "research" ? c.subject : null) ?? ""));
}

const VISUAL: Record<StepState, Visual> = {
  done: "done",
  running: "running",
  current: "running",
  blocked: "broken",
  gate: "wait",
  ready: "pending",
  pending: "pending",
};

function sub(visual: Visual, points: Point[], gate: boolean, waiting: string): string {
  const m = msg().plan;
  const finished = points.filter((p) => p === "done").length;
  if (visual === "broken") return m.stopped;
  if (visual === "wait") return m.waitsForYou;
  if (visual === "running") return points.length ? m.runningOf(finished, points.length) : m.running;
  if (visual === "done") return gate ? m.approved : points.length ? m.subagents(points.length) : m.done;
  return waiting;
}

function planNodes(
  job: Row,
  steps: StepWithRequest[],
  map: Map | null,
  runs: RunDetail[],
  graph: PlanGraph | null,
  dagState: DagStateView | null,
  activity: Activity | null,
  growths: GrowthRecord[],
): TreeNode[] {
  const m = msg().plan;
  const dag = graph?.mode === "dag";
  const dagStateOf = (p: CombinationStep, i: number): StepState => {
    const e = dagState?.nodes?.[p.name]?.state;
    if (e === "done") return "done";
    if (e === "failed") return "blocked";
    if (e === "running") return "running";
    if (p.approves && job.stage === "wait") return "gate";
    return e === "pending" ? "pending" : stepState(job, steps, i, []);
  };
  return steps.map((p, i) => {
    const runsNow = activity?.step === p.name;
    const visual: Visual = runsNow ? "running" : VISUAL[dag ? dagStateOf(p, i) : stepState(job, steps, i, [])];
    const points = nodePoints(p.name, activity, p.approves ? [] : runsOfNode(p, runs, map), job, visual === "running");
    const focuses = p.map_divergence?.length || p.divergence?.length;
    const waiting = p.researches && map ? m.areas(map.areas.length) : focuses ? m.focuses(focuses) : stepMeta(p) || m.pending;
    const request = requestedBy(p, growths);
    const asked = request?.asked ?? p.requested_by ?? null;
    const base = sub(visual, points, Boolean(p.approves), waiting);
    return {
      itemKey: p.name,
      index: i,
      title: stepTitle(p),
      sub: asked ? `${base} · ${m.requestedBy(asked)}` : base,
      visual,
      gate: Boolean(p.approves),
      points,
      whyText: request?.why ?? null,
    };
  });
}

/// The nodes, waves and edges of a task's graph. Always comes from the plan: without a plan there are no nodes.
export function graphOf(
  job: Row,
  steps: CombinationStep[],
  map: Map | null,
  runs: RunDetail[],
  graph: PlanGraph | null,
  dagState: DagStateView | null,
  activity: Activity | null,
  growths: GrowthRecord[] = [],
): { nodes: TreeNode[]; waves: string[][]; dependencies: Record<string, string[]> } {
  const nodes = planNodes(job, steps, map, runs, graph, dagState, activity, growths);
  const itemKeys = nodes.map((n) => n.itemKey);
  const waves = graph?.waves.length && steps.length ? graph.waves : itemKeys.map((c) => [c]);
  const dependencies =
    graph && steps.length ? graph.dependencies : Object.fromEntries(itemKeys.slice(1).map((c, i) => [c, [itemKeys[i]]]));
  return { nodes, waves, dependencies };
}
