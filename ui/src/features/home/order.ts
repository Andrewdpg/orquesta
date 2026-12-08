import type { Operation, Pending, Project, Row } from "../../api";
import { msg } from "../../i18n/index.ts";

const itemKey = (x: { project?: string | null; job: string }) => `${x.project ?? ""}/${x.job}`;

export function jobsOrder(jobs: Row[], pending: Pending[]) {
  const withPending = new Set(pending.map(itemKey));
  const waitingOnes = jobs.filter((t) => withPending.has(itemKey(t)));
  // Array.sort is stable: within each group the input order is kept.
  waitingOnes.sort((a, b) => Number(b.stage === "halted") - Number(a.stage === "halted"));
  const runningItems = jobs.filter((t) => !withPending.has(itemKey(t)) && t.in_progress);
  // Without approval the server's order is kept (stable sort); `ultima` is a name, not a date.
  const closedOnes = jobs
    .filter((t) => !withPending.has(itemKey(t)) && !t.in_progress)
    .sort((a, b) => (b.approval?.unix ?? -1) - (a.approval?.unix ?? -1));
  return { waitingOnes, runningItems, closedOnes };
}

export type ModuleGroup = { module: string | null; jobs: Row[] };

/// Jobs by tag, in alphabetical order; those without a module go last in their own group.
export function groupByModule(jobs: Row[]): ModuleGroup[] {
  const byModule = new Map<string, Row[]>();
  for (const t of jobs) {
    const itemKey = t.module ?? "";
    byModule.set(itemKey, [...(byModule.get(itemKey) ?? []), t]);
  }
  return [...byModule.entries()]
    .sort(([a], [b]) => (a === "" ? 1 : b === "" ? -1 : a.localeCompare(b)))
    .map(([module, ready]) => ({ module: module || null, jobs: ready }));
}

export type Recent = { project: string; text: string; unix: number; broken: boolean };

const WEEK = 7 * 86400;

export function recents(projects: Project[], operations: Operation[], nowSeconds: number, limit = 5): Recent[] {
  const m = msg().home;
  const out: Recent[] = [];
  for (const o of operations) {
    if (o.end == null) continue;
    const broken = o.state === "error";
    out.push({ project: o.project_name, text: broken ? m.opFailed(o.title) : m.opDone(o.title), unix: o.end, broken });
  }
  for (const p of projects) {
    for (const t of p.jobs) {
      if (!("job" in t)) continue;
      if (t.rejection) out.push({ project: p.name, text: m.rejectedStep(t.job), unix: t.rejection.unix, broken: true });
      if (t.approval) out.push({ project: p.name, text: m.approvedJob(t.job), unix: t.approval.unix, broken: false });
    }
  }
  return out
    .filter((r) => nowSeconds - r.unix <= WEEK)
    .sort((a, b) => b.unix - a.unix)
    .slice(0, limit);
}

export function howLongAgo(unix: number, nowSeconds: number): string {
  const m = msg().home;
  const s = Math.max(0, nowSeconds - unix);
  if (s < 60) return m.now;
  if (s < 3600) return m.minutesAgo(Math.floor(s / 60));
  if (s < 86400) return m.hoursAgo(Math.floor(s / 3600));
  const d = Math.floor(s / 86400);
  return d === 1 ? m.yesterday : m.daysAgo(d);
}
