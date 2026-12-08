import { msg } from "../../i18n/index.ts";
import { validName } from "../plan/planModel.ts";

/// A job of a journey as the editor holds it. `key` is stable while the name is edited; `after` holds keys.
export type JobDoc = { key: string; name: string; intent: string; task: string; options: string[]; after: string[] };
export type JourneyDoc = { description: string; jobs: JobDoc[] };

const obj = (v: unknown): Record<string, unknown> | null => (v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null);
const str = (v: unknown): string => (typeof v === "string" ? v : "");
const list = (v: unknown): string[] => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);

/// The doc of a `definition` the server gave, or `null` if it is not the shape of a journey. A job with no
/// `after` starts from the one before it (the first, from none): the editor always holds it explicitly.
export function journeyDoc(def: unknown): JourneyDoc | null {
  const d = obj(def);
  if (!d || !Array.isArray(d.jobs)) return null;
  const raw = d.jobs.map(obj);
  if (raw.some((j) => !j)) return null;
  const names = raw.map((j) => str(j?.name));
  const jobs = raw.map((j, i): JobDoc => {
    const after = Array.isArray(j?.after) ? list(j?.after) : i ? [names[i - 1]] : [];
    return {
      key: `j${i}`,
      name: names[i],
      intent: str(j?.intent),
      task: str(j?.task),
      options: list(j?.options),
      after: after.map((n) => `j${names.indexOf(n)}`).filter((k) => k !== "j-1"),
    };
  });
  return { description: str(d.description), jobs };
}

/// The jobs with each after the ones it starts from (the order of the list, kept where it already holds).
export function ordered(jobs: JobDoc[]): JobDoc[] {
  const left = [...jobs];
  const out: JobDoc[] = [];
  while (left.length) {
    const i = left.findIndex((j) => j.after.every((k) => out.some((o) => o.key === k) || !jobs.some((x) => x.key === k)));
    if (i < 0) return jobs;
    out.push(...left.splice(i, 1));
  }
  return out;
}

/// What the engine reads: `after` is written only when it is not what the list order already says.
export function journeyDefinition(doc: JourneyDoc): unknown {
  const jobs = ordered(doc.jobs);
  const nameOf = (k: string) => jobs.find((j) => j.key === k)?.name ?? "";
  return {
    ...(doc.description ? { description: doc.description } : {}),
    jobs: jobs.map((j, i) => {
      const after = j.after.map(nameOf);
      const plain = i ? after.length === 1 && after[0] === jobs[i - 1].name : after.length === 0;
      return {
        name: j.name,
        intent: j.intent,
        ...(j.task ? { task: j.task } : {}),
        ...(j.options.length ? { options: j.options } : {}),
        ...(plain ? {} : { after }),
      };
    }),
  };
}

export const newJourneyDefinition = (intent: string) => ({ jobs: [{ name: "first", intent }] });

/// The jobs that start from `key`, directly or through others: it cannot also start from them.
export function descendants(jobs: JobDoc[], key: string): Set<string> {
  const out = new Set<string>();
  const walk = (k: string) => jobs.filter((j) => j.after.includes(k) && !out.has(j.key)).forEach((j) => { out.add(j.key); walk(j.key); });
  walk(key);
  return out;
}

/// What is plainly wrong, before asking the engine (which has the last word).
export function checkJourney(doc: JourneyDoc): string | null {
  const t = msg().templates;
  if (!doc.jobs.length) return t.needJob;
  const seen = new Set<string>();
  for (const j of doc.jobs) {
    if (!validName(j.name)) return t.jobNameRule(j.name);
    if (seen.has(j.name)) return t.jobRepeated(j.name);
    seen.add(j.name);
    if (!j.intent) return t.jobNeedsIntent(j.name);
  }
  return ordered(doc.jobs) === doc.jobs && doc.jobs.some((j) => j.after.length) && cyclic(doc.jobs) ? t.jobsCycle : null;
}

const cyclic = (jobs: JobDoc[]) => jobs.some((j) => descendants(jobs, j.key).has(j.key));
