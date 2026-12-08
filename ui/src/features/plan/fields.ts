import type { CombinationStep } from "../../api";

export type AdvancedField = "session" | "shape" | "measures" | "research" | "freezes" | "mutation" | "divergence";

/// The advanced fields that apply to a step. An approval does not run an agent, so it has none.
/// "investiga" and "divergencia" apply by presence: such a step is marked in the inspector and only then completed.
export function advancedFields(step: CombinationStep): AdvancedField[] {
  if (step.approves) return [];
  const fields: AdvancedField[] = ["session", "shape"];
  if (step.instrument || step.measures != null) fields.push("measures");
  if (step.researches != null) fields.push("research");
  if (step.divergence != null || step.map_divergence != null) fields.push("divergence");
  if (step.writes?.length) fields.push("freezes", "mutation");
  return fields;
}

/// Paths typed by hand in a field: separated by comma or by line, without empty ones.
export function routes(text: string): string[] {
  return text
    .split(/[,\n]/)
    .map((r) => r.trim())
    .filter(Boolean);
}
