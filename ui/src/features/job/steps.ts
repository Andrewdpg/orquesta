import type { RunDetail, DagStateView, CombinationStep, Row } from "../../api";
import { subagentLabel, subagentInfo, type SubagentInfo } from "./subagents.ts";

export interface SessionGroup {
  session: string;
  runs: RunDetail[];
  info: SubagentInfo;
  labelText: string;
}

export function groupSessions(runs: RunDetail[]): SessionGroup[] {
  const groups: SessionGroup[] = [];
  for (const c of runs) {
    const itemKey = c.session ?? "";
    const last = groups.at(-1);
    if (last && last.session === itemKey) {
      last.runs.push(c);
    } else {
      const info = subagentInfo(c);
      groups.push({ session: itemKey, runs: [c], info, labelText: subagentLabel(info) });
    }
  }
  return groups;
}

export function runsOfStep(step: CombinationStep, runs: RunDetail[]): RunDetail[] {
  return runs.filter((c) => c.step === step.name);
}

/// Steps that already ran and cannot be edited. The plan state takes precedence; without it, the cursor.
export function doneSteps(job: Pick<Row, "cursor">, steps: CombinationStep[], dagState: DagStateView | null): string[] {
  const nodes = dagState?.nodes ?? {};
  if (Object.keys(nodes).length) return steps.filter((p) => nodes[p.name]?.state === "done").map((p) => p.name);
  return steps.slice(0, Math.max(0, Math.min(job.cursor, steps.length))).map((p) => p.name);
}

export type StepState = "done" | "current" | "running" | "blocked" | "ready" | "gate" | "pending";

export function stepState(job: Row, steps: CombinationStep[], index: number, approvedItems: string[]): StepState {
  const p = steps[index];
  if (!p) return "pending";
  const cursor = Math.max(0, Math.min(job.cursor, steps.length));
  const isGate = Boolean(p.approves);
  if (isGate && p.approves && approvedItems.some((a) => a === p.approves)) return "done";
  if (index < cursor) return "done";
  if (index > cursor) return "pending";
  if (isGate) return job.stage === "approved" || job.stage === "closed" ? "done" : "gate";
  if (job.stage === "halted") return "blocked";
  if (job.stage === "approved" || job.stage === "closed") return "done";
  if (job.in_progress && (job.in_progress.step === p.name || job.in_progress.step.startsWith(p.name))) return "running";
  if (["ready", "paused", "wait", "proposal"].includes(job.stage)) return "ready";
  return "current";
}

/// The agent steps still to run: not done, with no run yet, and not an approval (nobody runs it).
export function queuedSteps(steps: CombinationStep[], runs: RunDetail[], done: string[]): CombinationStep[] {
  return steps.filter((s) => !s.approves && !done.includes(s.name) && !runsOfStep(s, runs).length);
}

/// The key of a session group, to pick it in the step panel.
export const groupKey = (g: SessionGroup): string => `${g.session}-${g.runs[0].name}`;
