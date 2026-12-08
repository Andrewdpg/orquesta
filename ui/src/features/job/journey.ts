import type { OriginRef, OriginView, Pending, Project, Row, Stage } from "../../api";
import { projectOf } from "../project/project.ts";

/** A job next to another in a journey, with the state the pill shows; `row` is null when it is not in the workspace. */
export type Neighbor = { project: string; job: string; row: Row | null };

const same = (a: OriginRef, b: OriginRef) => a.project === b.project && a.job === b.job;

/// The direct neighbors of a job: those it continues (its `part_of`) and those that continue it, which are
/// the jobs of any project that list it as an origin. Nothing further: the whole journey is on its own canvas.
export function neighbors(projects: Project[], here: OriginRef): { from: Neighbor[]; follows: Neighbor[] } {
  const rows = projects.flatMap((p) => projectOf(p.jobs));
  const find = (ref: OriginRef) => rows.find((r) => r.project === ref.project && r.job === ref.job) ?? null;
  const self = find(here);
  return {
    from: (self?.part_of ?? []).map((ref) => ({ ...ref, row: find(ref) })),
    follows: rows
      .filter((r) => (r.part_of ?? []).some((o) => same(o, here)))
      .map((r) => ({ project: r.project ?? "", job: r.job, row: r })),
  };
}

/// How a pill is colored: approved, stopped, running or none of those (waiting or not yet started).
export function tone(row: Row | null): "approved" | "halted" | "running" | "idle" {
  if (!row) return "idle";
  if (row.stage === "approved") return "approved";
  if (row.stage === "halted") return "halted";
  if (row.in_progress || row.lock) return "running";
  return "idle";
}

/// The words a pill or node says about the job: one for the three states that have their own, the stage otherwise.
export function stateWord(
  row: Row,
  words: { approved: string; halted: string; running: string },
  stage: (s: Stage) => string,
): string {
  const t = tone(row);
  return t === "idle" ? stage(row.stage as Stage) : words[t];
}

/// Every job reachable from `here` by going to what it continues or to what continues it: the whole journey, in any
/// direction. A job nobody links is a journey of one.
export function component(projects: Project[], here: OriginRef): Row[] {
  const rows = projects.flatMap((p) => projectOf(p.jobs));
  const found: Row[] = [];
  const queue: OriginRef[] = [here];
  while (queue.length) {
    const ref = queue.shift()!;
    const row = rows.find((r) => r.project === ref.project && r.job === ref.job);
    if (!row || found.includes(row)) continue;
    found.push(row);
    for (const o of row.part_of ?? []) queue.push(o);
    for (const r of rows) if ((r.part_of ?? []).some((o) => same(o, ref))) queue.push({ project: r.project ?? "", job: r.job });
  }
  return found;
}

/// The canvas columns of a journey: a job goes one column after the furthest of the jobs it continues, so every
/// arrow points right. Edges only count origins inside the journey.
export function layout(jobs: Row[]): { waves: string[][]; dependencies: Record<string, string[]> } {
  const key = (r: OriginRef) => `${r.project}/${r.job}`;
  const inside = new Set(jobs.map((r) => key({ project: r.project ?? "", job: r.job })));
  const origins = (r: Row) => (r.part_of ?? []).map(key).filter((k) => inside.has(k));
  const depth = new Map<string, number>();
  const level = (r: Row, path: string[]): number => {
    const k = key({ project: r.project ?? "", job: r.job });
    const known = depth.get(k);
    if (known !== undefined) return known;
    // A cycle cannot be saved (the engine refuses it), but a hand-edited disk must not hang the page.
    if (path.includes(k)) return 0;
    const before = origins(r).map((o) => jobs.find((x) => key({ project: x.project ?? "", job: x.job }) === o)!);
    const d = before.length ? 1 + Math.max(...before.map((b) => level(b, [...path, k]))) : 0;
    depth.set(k, d);
    return d;
  };
  const waves: string[][] = [];
  for (const r of jobs) {
    const k = key({ project: r.project ?? "", job: r.job });
    (waves[level(r, [])] ??= []).push(k);
  }
  return {
    waves: waves.filter(Boolean),
    dependencies: Object.fromEntries(jobs.map((r) => [key({ project: r.project ?? "", job: r.job }), origins(r)])),
  };
}

/// The halted origins that keep this job from being approved. The engine refuses the approval; this is only
/// what the page says about it, so it applies only while the plan is what waits for approval.
export function blockedBy(origins: OriginView[], pending: Pending | null): string[] {
  if (pending?.action !== "approve_combination") return [];
  return origins.filter((o) => o.halted).map((o) => o.job);
}

/// The approved jobs of a journey that nothing continues yet: each gets a «What next?» node beside it.
export function leaves(jobs: Row[]): Row[] {
  const used = new Set(jobs.flatMap((r) => (r.part_of ?? []).map((o) => `${o.project}/${o.job}`)));
  return jobs.filter((r) => r.stage === "approved" && !used.has(`${r.project ?? ""}/${r.job}`));
}

/// The name a person reads for the intent a job started from: the built-in ones have a text per language,
/// one of the project's own shows its template name. Nothing for a job made by hand.
export function intentLabel(intent: string | undefined, texts: Record<string, string>): string | null {
  return intent ? (texts[intent] ?? intent) : null;
}
