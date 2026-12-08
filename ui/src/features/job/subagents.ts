import type { CombinationStep, RunDetail, RunRole } from "../../api";
import { fileName } from "../../lib/format.ts";
import { msg } from "../../i18n/index.ts";
import { isLog, type VisibleFile } from "./artifacts.ts";

/// What a run is comes from the server (`role`, `shape`, `subject`, `step`): it is not read from the name.
export type SubagentKind = RunRole;

export interface SubagentInfo {
  name: string;
  number: string | null;
  base: string;
  shape: boolean;
  kind: SubagentKind;
  role: string;
  area: string | null;
  focus: string | null;
  step: string | null;
}

type RunClass = Pick<RunDetail, "name" | "role" | "shape" | "subject" | "step">;

/// The number is the engine's own (`56-research-users`); the rest of the name is only shown when the role
/// says nothing (`other`).
export function subagentInfo(run: RunClass): SubagentInfo {
  const m = msg().job;
  const parts = run.name.match(/^(\d+)-(.+)$/);
  const number = parts?.[1] ?? null;
  const base = (parts?.[2] ?? run.name).replace(/-shape$/, "");
  const roles: Record<RunRole, string> = {
    author: m.roleAuthor,
    follow_up: m.roleFollowUp,
    review: m.roleReview,
    fix: m.roleFix,
    research: m.roleResearch,
    divergence: m.roleDivergence,
    map: m.roleMap,
    structure: m.roleStructure,
    writing: m.roleWriting,
    judge: m.roleJudge,
    instrument: m.roleInstrument,
    proposer: m.roleProposer,
    other: base.replaceAll("-", " "),
  };
  return {
    name: run.name,
    number,
    base,
    shape: run.shape,
    kind: run.role,
    role: roles[run.role],
    area: run.role === "research" ? run.subject : null,
    focus: run.role === "divergence" ? run.subject : null,
    step: run.step,
  };
}

export function subagentLabel(info: SubagentInfo): string {
  const extra = info.area ?? info.focus;
  return `${info.role}${extra ? ` · ${extra}` : ""}${info.shape ? ` · ${msg().job.shape}` : ""}`;
}

/// The plan step a run belongs to: the one the server says.
export function stepOfSubagent(info: SubagentInfo, steps: CombinationStep[]): CombinationStep | null {
  return steps.find((p) => p.name === info.step) ?? null;
}

export function subagentTask(run: RunClass, steps: CombinationStep[], task: string): string {
  const info = subagentInfo(run);
  const step = stepOfSubagent(info, steps);
  const m = msg().job;

  if (info.kind === "author") return task;
  if (info.kind === "follow_up") return m.taskFollowUp;
  if (info.shape) return m.taskShape;
  if (info.kind === "review") return m.taskReview;
  if (info.kind === "fix") return m.taskFix;
  if (info.kind === "proposer") return m.taskProposer;
  if (info.kind === "research") {
    const queue = info.area ? `\n\n${m.mapArea(info.area)}` : "";
    return (step?.task ?? m.taskResearch) + queue;
  }
  if (info.kind === "divergence") {
    const queue = info.focus ? `\n\n${m.focusOf(info.focus)}` : "";
    return (step?.task ?? m.taskDivergence) + queue;
  }
  if (step?.task) return step.task;
  if (info.kind === "structure") return m.taskStructure;
  if (info.kind === "map") return m.taskMap;
  if (info.kind === "writing") return m.taskWriting;
  return task;
}

/// The file an intervention produced, so the chat does not end in nothing. It is not
/// exhaustive: the tree has all the outputs; here the most direct one is linked.
export function subagentFile(info: SubagentInfo, files: VisibleFile[]): VisibleFile | null {
  const candidates = files.filter((a) => !isLog(a.kind));
  if (info.kind === "research" && info.area) {
    const base = `research/${info.area}/`;
    return (
      candidates.find((a) => a.area && a.path === `${base}findings.md`) ??
      candidates.find(
        (a) => a.area && a.path.startsWith(base) && !a.path.includes(".tmp/") && a.kind !== "html",
      ) ??
      null
    );
  }
  if (info.kind === "divergence" && info.focus) {
    return (
      candidates.find((a) => a.path.includes("divergence") && a.path.includes(`-${info.focus}.md`)) ??
      candidates.find((a) => a.path.includes("divergence") && a.path.includes(info.focus!)) ??
      null
    );
  }
  if (info.kind === "review") {
    const ofStep = info.number
      ? candidates.filter((a) => new RegExp(`^${info.number}-review`).test(a.path))
      : [];
    return (
      ofStep[0] ??
      candidates.find((a) => /review/i.test(fileName(a.path))) ??
      candidates.find((a) => /review/i.test(a.path)) ??
      null
    );
  }
  if (info.kind === "structure") {
    return candidates.find((a) => fileName(a.path) === "structure.yaml" && a.path.startsWith("approved-")) ?? null;
  }
  if (info.kind === "map") {
    return candidates.find((a) => fileName(a.path) === "map.yaml" && a.path.startsWith("approved-")) ?? null;
  }
  return null;
}
