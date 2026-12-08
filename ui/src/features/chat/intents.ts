import type { IntentStepView, IntentView } from "../../api";

/** The intents that can start a job: the invalid ones are for the templates page, not for a chip. */
export function usable(list: IntentView[]): IntentView[] {
  return list.filter((i) => !i.error);
}

/** The intent a job would really start with: its fallback when the project lacks what it requires. */
export function effective(list: IntentView[], intent: IntentView): IntentView {
  const fallback = intent.degrades_to ? list.find((i) => i.name === intent.degrades_to && !i.error) : undefined;
  return fallback ?? intent;
}

/** The steps of the plan with those options on: a step with `when` needs its option, one with `unless` needs it off. */
export function stepsFor(intent: IntentView, on: string[]): IntentStepView[] {
  return intent.steps.filter((s) => (!s.when || on.includes(s.when)) && (!s.unless || !on.includes(s.unless)));
}

/** The name a person reads: the built-in intents and options have a text per language; one of their own, the template's. */
export function labelOf(
  item: { name: string; label: string; built_in?: boolean },
  texts: Record<string, string>,
): string {
  return item.built_in === false ? item.label : (texts[item.name] ?? item.label);
}

/** The intents to offer after a job, the ones its template suggests first (in its order), then the rest. */
export function offeredAfter<T extends { name: string }>(offered: T[], suggested: string[]): { list: T[]; highlighted: string | null } {
  const first = suggested.flatMap((n) => offered.filter((i) => i.name === n));
  const list = [...first, ...offered.filter((i) => !first.includes(i))];
  return { list, highlighted: first[0]?.name ?? null };
}
