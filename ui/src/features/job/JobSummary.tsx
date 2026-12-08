import type { CheckRow, RepoChange, RunDetail } from "../../api";
import { useMessages } from "../../i18n";

const SHOWN = 3;

/// What the author left: the files git sees changed (an agent that writes through the shell touches
/// none for its tools) plus the ones its runs touched. A derived line, not a sentence it wrote.
export function authorFiles(runs: RunDetail[], changes: RepoChange[]): string[] {
  const touched = runs.filter((r) => r.role === "author" || r.role === "follow_up" || r.role === "fix").flatMap((r) => r.files);
  return [...new Set([...changes.flatMap((r) => r.files.map((f) => f.file)), ...touched])];
}

/// The right column of the Flow tab while no step is picked: what the author left, files, cost and time,
/// and how each of the project's checks stands.
export function JobSummary({ files, checks }: { files: string[]; checks: CheckRow[] }) {
  const m = useMessages().job;
  const label = { pass: m.checkPass, red: m.checkRed, not_run: m.checkNotRun } as const;
  return (
    <aside className="panel summary" aria-label={m.summaryAria}>
      <section className="summary-card">
        <h3>{m.whatAuthorLeft}</h3>
        <p>
          {files.length
            ? m.authorChanged(files.length, files.slice(0, SHOWN).join(", "), Math.max(0, files.length - SHOWN))
            : m.authorNothing}
        </p>
      </section>
      <section className="summary-card">
        <h3>{m.projectChecks}</h3>
        {checks.length ? (
          checks.map((c) => (
            <div className="summary-check" key={c.name}>
              <span>{c.name}</span>
              <span className={`verdict ${c.state}`}>{label[c.state]}</span>
            </div>
          ))
        ) : (
          <p className="grey">{m.noChecks}</p>
        )}
      </section>
    </aside>
  );
}
