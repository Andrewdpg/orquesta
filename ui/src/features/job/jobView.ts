import type { Stage, Operation, Row, RunDetail, CombinationStep, Lock } from "../../api";
import type { Messages } from "../../i18n/types";
import { cost, duration } from "../../lib/format.ts";
import { howLongAgo } from "../home/order.ts";
import type { TreeNode } from "../plan/DagGraph";
import type { VisibleFile } from "./artifacts.ts";
import { groupKey, groupSessions } from "./steps.ts";
import { subagentLabel, subagentInfo, stepOfSubagent } from "./subagents.ts";
import { jobState, humanModel } from "./voice.ts";

/** A line of the evidence behind a decision: what it says and, when there is somewhere to go, how to open it. */
export type Evidence = { text: string; openItem: (() => void) | null };

/// The evidence paths a decision cites, said as a person would: a run by its agent, the plan as «the plan», files
/// by name. The engine's own bookkeeping is not something to look at, so it is left out.
export function evidenceOf(
  paths: string[],
  job: string,
  runs: RunDetail[],
  steps: CombinationStep[],
  files: VisibleFile[],
  m: Messages["job"],
  onOpenRun: (stepName: string, group: string | null) => void,
  onOpenFile: (a: VisibleFile) => void,
): Evidence[] {
  const evidence: Evidence[] = [];
  const prefix = `.orquesta/jobs/${job}/`;
  for (const e of paths) {
    const rel = e.startsWith(prefix) ? e.slice(prefix.length) : e;
    const shown = rel.startsWith("/") ? rel.slice(rel.lastIndexOf("/") + 1) : rel;
    const log = rel.match(/^(.+)\.(jsonl|err|log)$/);
    if (log) {
      const c = runs.find((x) => x.name === log[1]);
      const text = c ? m.runOf(subagentLabel(subagentInfo(c))) : "";
      if (c && !evidence.some((x) => x.text === text)) {
        const step = stepOfSubagent(subagentInfo(c), steps);
        evidence.push({
          text,
          openItem: () => {
            if (!step) return;
            const group = groupSessions(runs).find((x) => x.runs.some((runItem) => runItem.name === c.name));
            onOpenRun(step.name, group ? groupKey(group) : null);
          },
        });
      }
      continue;
    }
    if (shown === "state.json" || shown === "job.yaml") continue;
    const a = files.find((x) => x.path === rel);
    evidence.push({ text: shown === "combination.yaml" ? m.evidencePlan : shown, openItem: a ? () => onOpenFile(a) : null });
  }
  return evidence;
}

/// The one muted line under the job's title: where it is, how long ago, its module and its model.
export function jobMeta(
  messages: Messages,
  job: Row,
  running: boolean,
  operation: Operation | undefined,
  lock: Lock | null | undefined,
  runs: RunDetail[],
  pendingAction: string | undefined,
): string[] {
  const m = messages.job;
  const from = operation ? operation.start : lock?.from ?? runs.at(-1)?.when;
  const ago = from ? howLongAgo(from, Math.floor(Date.now() / 1000)) : null;
  return [
    running ? (ago ? m.runningFor(ago) : m.runningNow) : jobState(job.stage as Stage, pendingAction),
    !running && ago ? (ago === messages.home.now ? m.lastStepRecent : m.lastStep(ago)) : null,
    job.module ? m.moduleOf(job.module) : null,
    humanModel(job.model),
  ].filter((x): x is string => Boolean(x));
}

/// The job's numbers, each said once: shown in a strip under the graph.
export function jobTotals(m: Messages["job"], job: Row, nodes: TreeNode[], runs: RunDetail[], visible: number): { label: string; value: string; note?: string }[] {
  const sessions = nodes.reduce((n, x) => n + x.points.filter((p) => p !== "queue").length, 0);
  const unclosed = job.runs_without_cost_data > 0 || job.interrupted != null || runs.some((c) => !c.closed);
  return [
    { label: m.totalSubagents, value: String(sessions) },
    { label: m.totalCost, value: `${cost(job.cost_usd)}${unclosed ? ` ${m.partial}` : ""}` },
    ...(job.max_cost_usd != null ? [{ label: m.totalBudget, value: cost(Math.max(0, job.max_cost_usd - job.cost_usd)), note: m.totalBudgetOf(cost(job.max_cost_usd)) }] : []),
    ...(job.seconds ? [{ label: m.totalTime, value: duration(job.seconds) }] : []),
    { label: m.filesTile, value: String(visible) },
  ];
}
