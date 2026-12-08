import type { Action, Stage, Pending, PendingView, Project } from "../../api";
import { msg } from "../../i18n/index.ts";

const ACTION_ORDER: Record<string, number> = {
  decide: 0,
  catch_up: 0,
  approve_output: 1,
  approve_combination: 2,
  review: 3,
  fix: 3,
  check: 3,
  run: 4,
  resume: 5,
  approve_job: 6,
  pause: 7,
  close: 8,
  reject_combination: 9,
  reject_output: 9,
};

const STAGE_ORDER: Record<Stage, number> = {
  halted: 0,
  wait: 1,
  proposal: 2,
  ready: 3,
  paused: 4,
  run: 5,
  approved: 6,
  closed: 7,
};

export function pendingOrder(p: Pending): number {
  return (STAGE_ORDER[p.stage as Stage] ?? 9) * 10 + (ACTION_ORDER[p.action] ?? 10);
}

export function pendingOf(items: PendingView[]): Pending[] {
  return items.filter((x): x is Pending => "action" in x);
}

export function pendingOfJob(p: Project, job: string): Pending[] {
  return pendingOf(p.pending).filter((x) => x.job === job);
}

export function pendingKey(p: Pending): string {
  const question =
    typeof p.detail === "object" && p.detail && "question" in p.detail
      ? String((p.detail as { question: unknown }).question)
      : "";
  return `${p.action}:${question}`;
}

export function choosePending(pending: Pending[], itemKey: string | null): Pending | null {
  return pending.find((p) => pendingKey(p) === itemKey) ?? pending[0] ?? null;
}

export function questionOfPending(p: Pending | null): string | null {
  return p && p.action === "decide" && typeof p.detail === "object" && p.detail && "question" in p.detail
    ? String((p.detail as { question: unknown }).question)
    : null;
}

export function globalPending(projects: Project[]): (Pending & { projectLabel: string })[] {
  return projects
    .flatMap((p) => pendingOf(p.pending).map((x) => ({ ...x, projectLabel: p.name })))
    .sort(
      (a, b) =>
        pendingOrder(a) - pendingOrder(b) ||
        a.projectLabel.localeCompare(b.projectLabel) ||
        a.job.localeCompare(b.job),
    );
}

export type ActionName = Action["action"];

/// The actions the UI can run directly; the others have their own flow.
export function uiAction(action: string): { kind: ActionName; label: string } | null {
  const m = msg().decisions;
  switch (action) {
    case "approve_combination":
      return { kind: "approve", label: m.approveCombination };
    case "approve_output":
      return { kind: "approve", label: m.approveOutput };
    case "approve_job":
      return { kind: "approve", label: m.approveJob };
    case "continue":
      return { kind: "continue", label: m.keepGoing };
    case "catch_up":
      return { kind: "catch-up", label: m.catchUp };
    case "rounds":
      return { kind: "rounds", label: m.moreRounds };
    case "review":
      return { kind: "review", label: m.review };
    case "fix":
      return { kind: "fix", label: m.fix };
    case "check":
      return { kind: "check", label: m.checkBases };
    case "run":
      return { kind: "run", label: m.run };
    case "resume":
      return { kind: "resume", label: m.resume };
    case "pause":
      return { kind: "pause", label: m.pause };
    case "close":
      return { kind: "close", label: m.close };
    default:
      return null;
  }
}
