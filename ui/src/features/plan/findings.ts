import type { AreaFindings, FindingView } from "../../api";

/// What one area found, in the order of its `findings.md`; nothing when the area has not been researched.
export function findingsOf(all: AreaFindings[], area: string): FindingView[] {
  return all.find((a) => a.area === area)?.findings ?? [];
}
