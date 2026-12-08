import type { Action, OriginView } from "../../api";

/// The two answers to an out-of-date base (A.5). Reworking is the existing catch-up step, which reads
/// the origin's new output; keeping it re-links the origin with `keep_base`, which runs nothing.
export function reworkRequest(project: string, job: string): Action {
  return { action: "catch-up", project, job, seen: false };
}

export function keepRequest(project: string, job: string, o: OriginView): Action {
  return { action: "link", project, job, part_of: [{ project: o.project, job: o.job }], keep_base: true };
}

/// Reopens the origin itself (it may be in another project): the way to correct what a finding of this job
/// says belongs to it. The job brings itself up to date afterwards with its catch-up.
export function reopenOriginRequest(o: OriginView, reason: string): Action {
  return { action: "reopen", project: o.project, job: o.job, reason };
}

/// Catch-up only runs on a job that already ran (the same stages as its pending item).
export function canRework(stage: string): boolean {
  return stage === "run" || stage === "approved";
}
