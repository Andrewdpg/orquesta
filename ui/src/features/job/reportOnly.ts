import type { CombinationStep } from "../../api";

/// Mirrors the engine's `is_report_only`: an agent step whose `writes` are all `.orquesta-*` (or empty).
/// Such a step has no questions channel: its doubts go into its report.
export function isReportOnly(step: CombinationStep | null | undefined): boolean {
  if (!step || !step.harness || step.approves) return false;
  if (step.shape === "review" || step.divergence?.length || step.map_divergence?.length) return false;
  if (step.instrument || step.proposes_structure || step.proposes_map || step.researches) return false;
  if (!step.writes) return false;
  return step.writes.every((w) => w.replace(/^\.\//, "").startsWith(".orquesta-"));
}
