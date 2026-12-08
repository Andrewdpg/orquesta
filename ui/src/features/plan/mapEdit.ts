import type { AreaAgent, Map, MapArea } from "../../api";

/// The edits of the research map, as pure functions: each takes the map and returns the new one. The
/// server checks the result with the same rules the approval uses; these only keep the shape sensible.

/// Who will research the areas that are to be researched, with how many each: the area's own agent or, without one,
/// the default. Most used first, so the footer reads «haiku ×11, sonnet ×1».
export function agentSummary(map: Map, defaultAgent: string): [string, number][] {
  const count = new globalThis.Map<string, number>();
  for (const a of map.areas) {
    if (a.decision !== "research") continue;
    const who = a.agent?.model ?? defaultAgent;
    count.set(who, (count.get(who) ?? 0) + 1);
  }
  return [...count.entries()].sort((x, y) => y[1] - x[1]);
}

/// How many areas are researched at once: the concurrency cap, but never more than there are areas to research.
/// Nothing when the cap is unknown or there is nothing to research.
export function atOnce(map: Map, cap: number | null): number | null {
  const n = map.areas.filter((a) => a.decision === "research").length;
  return cap && n ? Math.min(cap, n) : null;
}

/// Area names are folders: lowercase letters, digits and hyphens.
export const validAreaName = (name: string): boolean => /^[a-z0-9]+(-[a-z0-9]+)*$/.test(name);

/// What a person typed, as the name it would have: `Pricing & fees` → `pricing-fees`.
export function areaSlug(text: string): string {
  return text
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

const sameAgent = (a?: AreaAgent | null, b?: AreaAgent | null): boolean =>
  (a?.model ?? null) === (b?.model ?? null) && (a?.harness ?? null) === (b?.harness ?? null);

/// Takes areas out. A map without areas is not a map: the last one stays.
export function removeAreas(map: Map, names: string[]): Map {
  const areas = map.areas.filter((a) => !names.includes(a.name));
  return areas.length ? { areas } : map;
}

/// Joins `names` into the first of them: its questions and `why` are the sum, it came from the union of
/// their proposals, and it keeps an agent only if they all had the same one.
export function mergeAreas(map: Map, names: string[]): Map {
  const chosen = map.areas.filter((a) => names.includes(a.name));
  if (chosen.length < 2) return map;
  const [first, ...rest] = chosen;
  const unique = (xs: string[]) => [...new Set(xs.map((x) => x.trim()).filter(Boolean))];
  const merged: MapArea = {
    ...first,
    decision: "research",
    why: unique(chosen.map((a) => a.why)).join(" "),
    questions: unique(chosen.flatMap((a) => a.questions)),
    from: unique(chosen.flatMap((a) => a.from ?? [])),
    agent: rest.every((a) => sameAgent(a.agent, first.agent)) ? first.agent : null,
  };
  return { areas: map.areas.filter((a) => a === first || !names.includes(a.name)).map((a) => (a === first ? merged : a)) };
}

/// Splits one area in two: the new one takes the questions at `moved` (positions) and the rest stay. Both keep the
/// reason, where it came from and the agent; the new one goes right after the original. `null` if the name is not a
/// free valid one, or if either side would be left without questions.
export function splitArea(map: Map, name: string, newName: string, moved: number[]): Map | null {
  const from = map.areas.find((a) => a.name === name);
  if (!from || from.decision !== "research" || !validAreaName(newName) || map.areas.some((a) => a.name === newName)) return null;
  const take = from.questions.filter((_, i) => moved.includes(i));
  const keep = from.questions.filter((_, i) => !moved.includes(i));
  if (!take.length || !keep.length) return null;
  const areas = map.areas.flatMap((a) => (a === from ? [{ ...a, questions: keep }, { ...a, name: newName, questions: take }] : [a]));
  return { areas };
}

/// A new area to research. It needs a valid name that is not taken and at least one question.
export function addArea(map: Map, name: string, why: string, question: string): Map | null {
  const questions = question.trim() ? [question.trim()] : [];
  if (!validAreaName(name) || map.areas.some((a) => a.name === name) || !questions.length) return null;
  return { areas: [...map.areas, { name, decision: "research", why: why.trim(), questions, from: [], agent: null }] };
}

/// Gives `names` this agent; `null` takes them back to the step's own.
export function setAgent(map: Map, names: string[], agent: AreaAgent | null): Map {
  return { areas: map.areas.map((a) => (names.includes(a.name) ? { ...a, agent } : a)) };
}

/// Changes what the person can write of one area. The name is its folder and does not change.
export function updateArea(map: Map, name: string, patch: Partial<Pick<MapArea, "why" | "questions" | "decision">>): Map {
  return { areas: map.areas.map((a) => (a.name === name ? { ...a, ...patch } : a)) };
}

/// The proposals the areas came from, for the filter.
export const origins = (map: Map): string[] => [...new Set(map.areas.flatMap((a) => a.from ?? []))].sort();
