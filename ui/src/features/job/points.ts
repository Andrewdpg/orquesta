import type { Activity, Lock, RunDetail, Stage, Row } from "../../api";
import { isOld } from "../../lib/format.ts";
import { groupSessions } from "./steps.ts";

export type Point = "done" | "running" | "queue" | "broken";

/// A node's subagents as points. The running one is read live from activity; the rest, from
/// their sessions, same as the panel's rows. A step that has not run yet has no points: its
/// total is unknown.
export function nodePoints(
  step: string,
  activity: Activity | null,
  runs: RunDetail[],
  job: Pick<Row, "stage" | "last_run">,
  runsNow = false,
): Point[] {
  if (activity?.step === step) {
    // With parallelism there can be more than one unfinished agent: all run, none is queued.
    const aliveOnes: Point[] = activity.agents.map((a) => (a.ready ? "done" : "running"));
    const missingItems = Math.max(0, (activity.total_agents ?? 0) - aliveOnes.length);
    return [...aliveOnes, ...Array<Point>(missingItems).fill("queue")];
  }
  return groupSessions(runs).map((g) => {
    const last_run = g.runs.at(-1)!;
    // The same check the panel (StepView) uses for its "stalled" row.
    if (job.stage === "halted" && last_run.name === job.last_run) return "broken";
    return runsNow && !last_run.closed ? "running" : "done";
  });
}

export const POINTS_CAP = 24;

const PRIORITY: Record<Point, number> = { broken: 0, running: 1, done: 2, queue: 3 };

/// A node with dozens of sessions cannot become a wall of points: TOPE_PUNTOS are shown and the
/// rest is counted. When trimming, the broken and the running ones go first so they don't fall into the "+n".
export function capPoints(points: Point[]): { viewing: Point[]; more: number } {
  if (points.length <= POINTS_CAP) return { viewing: points, more: 0 };
  const viewing = [...points].sort((a, b) => PRIORITY[a] - PRIORITY[b]).slice(0, POINTS_CAP);
  return { viewing, more: points.length - POINTS_CAP };
}

/// A single answer to "is this task running right now?" for the graph and the panel. The engine
/// sends activity for every ready or paused task, including fan-outs that hung: it only counts
/// if there is a UI operation, a live lock, or if the activity is fresh on a ready task
/// (run from the terminal).
export function isRunning(stage: Stage, operation: boolean, activity: Activity | null, lock: Lock | null = null): boolean {
  if (operation || lock) return true;
  if (stage !== "ready" || !activity || activity.no_activity == null) return false;
  return !isOld(activity.no_activity);
}
