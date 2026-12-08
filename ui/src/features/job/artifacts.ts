import type { Artifact } from "../../api";
import { fileName } from "../../lib/format.ts";
import { msg } from "../../i18n/index.ts";

export type VisibleFile = Artifact & { area: boolean };

export function isLog(kind: string): boolean {
  return kind === "jsonl" || kind === "err" || kind === "log";
}

/// What is not UI: logs, working copies and machine files. The map and the structure
/// that were approved are shown: they are the plan a person signed off on.
export function isVisibleArtifact(a: VisibleFile): boolean {
  if (isLog(a.kind)) return false;
  const base = fileName(a.path);
  if (/^(job\.yaml|combination(\.approved|\.proposed)?\.yaml|diagrams-.+\.yaml)$/.test(base)) return false;
  // The exact prompt of a run is behind «Ver prompt exacto» in Activity, not a deliverable.
  if (/\.prompt\.md$/.test(base)) return false;
  if (/(^|\/)\.tmp\//.test(a.path) || a.path.startsWith(".tmp/")) return false;
  if (/^(original-|output-)/.test(a.path)) return false;
  if (/^approved-/.test(a.path)) return base === "map.yaml" || base === "structure.yaml";
  // The job's own `.orquesta-*` folders are machine files; one in the project's tree (the findings of
  // a research) is what the job produced.
  if (!a.area && a.path.startsWith(".orquesta-")) return false;
  return true;
}

const GROUP_ORDER = ["plan", "research", "divergences", "deliverables", "reviews", "others"];

export function artifactGroup(a: VisibleFile): string {
  const base = fileName(a.path);
  if (base === "map.yaml" || base === "structure.yaml") return "plan";
  if (a.path.includes("research/")) return "research";
  if (a.path.includes("divergence")) return "divergences";
  if (/review/i.test(a.path)) return "reviews";
  if (a.area) return "deliverables";
  return "others";
}

export function groupOrder(group: string): number {
  const i = GROUP_ORDER.indexOf(group);
  return i === -1 ? GROUP_ORDER.length : i;
}

const GROUP_KEY = {
  plan: "groupPlan",
  research: "groupResearch",
  divergences: "groupDivergences",
  deliverables: "groupDeliverables",
  reviews: "groupReviews",
  others: "groupOthers",
} as const;

/// The group name to display. `artifactGroup` returns the key (FileTree compares it): this translates it.
export function artifactGroupLabel(group: string): string {
  const key = GROUP_KEY[group as keyof typeof GROUP_KEY];
  return key ? msg().job[key] : group;
}

export function artifactLabel(a: VisibleFile): string {
  const m = msg().job;
  const area = a.path.match(/research\/([^/]+)\//)?.[1];
  if (area) return m.researchArea(area);
  if (a.path.includes("divergence")) {
    const focus = fileName(a.path)
      .replace(/\.md$/, "")
      .replace(/^divergence-/, "")
      .replace(/^(divergence-)?(map-)?/, "");
    return focus ? m.divergenceOf(focus) : m.divergence;
  }
  if (fileName(a.path) === "map.yaml") return m.mapApproved;
  if (fileName(a.path) === "structure.yaml") return m.structureApproved;
  if (/review/i.test(a.path)) {
    const step = a.path.match(/^(\d+)-review/)?.[1] ?? a.path.match(/(\d+)-review/)?.[1];
    return step ? m.reviewOf(step) : m.reviewLabel;
  }
  if (a.area) return m.deliverable;
  return m.output;
}

/// Files of the same stage, with the path relative to the group root. The tree is assembled in
/// the UI; here we only decide which file belongs to which group.
export function visibleFiles(artifacts: VisibleFile[]): VisibleFile[] {
  return artifacts.filter(isVisibleArtifact).sort((a, b) => {
    const ga = groupOrder(artifactGroup(a));
    const gb = groupOrder(artifactGroup(b));
    return ga - gb || a.path.localeCompare(b.path);
  });
}

/// The path shown under the group: in research, the area already is the group; elsewhere,
/// the file name is enough and avoids repeating `docs/entendimiento/` on every row.
export function routeInGroup(a: VisibleFile, group: string): string {
  if (group === "research") {
    const m = a.path.match(/research\/(.+)$/);
    return m?.[1] ?? a.path;
  }
  if (group === "divergences" || group === "reviews") return fileName(a.path);
  return a.path;
}
