import type { Decision, CombinationStep } from "../../api";

/// The graph node where a question was born: the step that wrote it.
export function nodeOfQuestion(step: string, steps: CombinationStep[]): number {
  const direct = steps.findIndex((p) => p.name === step);
  if (direct >= 0) return direct;
  // A subagent's question carries the name of its run (`research-users`): it belongs to the step whose name begins it.
  const p = steps.filter((s) => step.startsWith(`${s.name}-`)).sort((a, b) => b.name.length - a.name.length)[0];
  return p ? steps.indexOf(p) : 0;
}

/// Open and not being looked into by orquesta: the one waiting on the person. `enAveriguacion` are the
/// ids the server sends (`en_averiguacion`): a single rule, that of `decisiones::en_averiguacion`.
export const waitsForDecision = (d: Decision, investigating: ReadonlySet<string>): boolean =>
  d.mark === "open" && !investigating.has(d.id);

/// Waits on the person and blocks the work: the `libre` ones stay open without blocking anything.
export const blocksDecision = (d: Decision, investigating: ReadonlySet<string>): boolean =>
  waitsForDecision(d, investigating) && d.level !== "free";

export const isToInvestigate = (d: Decision, investigating: ReadonlySet<string>): boolean =>
  d.mark === "open" && investigating.has(d.id);

export type NodeSummary = { openCount: number; total: number };

export function questionsByNode(decisions: Decision[], steps: CombinationStep[], investigating: ReadonlySet<string>): Record<number, NodeSummary> {
  const out: Record<number, NodeSummary> = {};
  for (const d of decisions) {
    const i = nodeOfQuestion(d.step, steps);
    const r = (out[i] ??= { openCount: 0, total: 0 });
    r.total += 1;
    if (waitsForDecision(d, investigating)) r.openCount += 1;
  }
  return out;
}

/// First the blocking ones (the ones that cut in first), then the free ones, the ones orquesta is looking into, and finally
/// the resolved ones from newest to oldest.
export function questionsOrder(decisions: Decision[], investigating: ReadonlySet<string>): Decision[] {
  const weight = (d: Decision) =>
    d.mark !== "open" ? 4 : investigating.has(d.id) ? 3 : d.level === "short" ? 0 : d.level === "free" ? 2 : 1;
  return [...decisions].sort((a, b) => weight(a) - weight(b) || (weight(a) === 4 ? b.unix - a.unix : a.unix - b.unix));
}
