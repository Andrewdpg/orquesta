import type { FileChange, MessageChange, RepoChange } from "../../api";
import { msg } from "../../i18n/index.ts";

export interface RepoCommit {
  repo: RepoChange;
  pending: FileChange[];
  committed: FileChange[];
}

/// Splits each repo's state into what is still to be committed and what is already committed.
export function toCommit(repos: RepoChange[]): RepoCommit[] {
  return repos
    .map((repo) => ({
      repo,
      pending: repo.files.filter((a) => a.pending),
      committed: repo.files.filter((a) => !a.pending),
    }))
    .filter((r) => r.pending.length > 0 || r.committed.length > 0);
}

/// The step is named when there are several messages; the deterministic message notice always appears.
export function messageLabel(message: MessageChange, several: boolean): string {
  return [several ? message.step : null, message.by_agent ? null : msg().job.suggestedByOrquesta]
    .filter(Boolean)
    .join(" · ");
}

/// The files grouped by the folder they are in (`.` for the root), folders in order of name.
export function byFolder(files: FileChange[]): [string, FileChange[]][] {
  const groups = new Map<string, FileChange[]>();
  for (const f of files) {
    const at = f.file.lastIndexOf("/");
    const folder = at < 0 ? "." : f.file.slice(0, at);
    groups.set(folder, [...(groups.get(folder) ?? []), f]);
  }
  return [...groups].sort(([a], [b]) => a.localeCompare(b));
}

/// The lines a step added to and took from the project, summed over the files it touched; null when
/// no file of the step has a count (binary files, or a job from before the record).
export function linesOfStep(repos: RepoChange[], step: string): { added: number; removed: number } | null {
  const counted = repos.flatMap((r) => r.files).filter((f) => f.steps.includes(step) && f.added != null);
  if (!counted.length) return null;
  return { added: counted.reduce((n, f) => n + (f.added ?? 0), 0), removed: counted.reduce((n, f) => n + (f.removed ?? 0), 0) };
}
