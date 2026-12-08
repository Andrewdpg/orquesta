import type { Project } from "../../api";

export type NavItem = { project: Project; index: number; sub: boolean };

/// The navigation order: each git worktree right under its main project, as a subproject, when that
/// project is listed too; everything else in the workspace's order. `index` keeps each project's color.
export function navTree(projects: Project[]): NavItem[] {
  const ids = new Set(projects.map((p) => p.id));
  const parent = (p: Project) => (p.worktree && ids.has(p.worktree.of) ? p.worktree.of : null);
  const out: NavItem[] = [];
  projects.forEach((p, index) => {
    if (parent(p)) return;
    out.push({ project: p, index, sub: false });
    projects.forEach((w, i) => {
      if (parent(w) === p.id) out.push({ project: w, index: i, sub: true });
    });
  });
  return out;
}

/// The main project of a worktree, when it is in the workspace.
export function mainOf(projects: Project[], p: Project): Project | undefined {
  return p.worktree ? projects.find((x) => x.id === p.worktree?.of) : undefined;
}
