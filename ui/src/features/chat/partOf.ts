import type { OriginRequest, Project, Row } from "../../api";

export interface PartOfOption extends OriginRequest {
  labelText: string;
}

/// The jobs of all projects that a new job can take as its origin.
export function partOfOptions(projects: Project[]): PartOfOption[] {
  return projects.flatMap((p) =>
    p.error
      ? []
      : p.jobs
          // Without `isTrabajo`: api.ts cannot be imported from the node tests.
          .filter((t): t is Row => "stage" in t && !t.archived)
          .map((t) => ({ project: p.id, job: t.job, labelText: `${p.name} · ${t.job}` })),
  );
}
