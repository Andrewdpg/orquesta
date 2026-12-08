import { useState } from "react";
import type { RepoChange } from "../../api";
import { Changes } from "./Changes";
import { toCommit } from "./changes";
import { useMessages } from "../../i18n";

/// What still has to be committed, with the message each step left and the diff of every file; what is already
/// committed goes behind «Resolved».
export function ChangesTab({ project, job, repos }: { project: string; job: string; repos: RepoChange[] }) {
  const m = useMessages().job;
  const [showResolved, setShowResolved] = useState(false);
  const all = toCommit(repos);
  const pending = all.reduce((n, r) => n + r.pending.length, 0);
  const committed = all.reduce((n, r) => n + r.committed.length, 0);
  return (
    <div className="tab-body panes">
      {pending ? <Changes project={project} job={job} repos={repos} /> : <p className="grey">{m.changesNothing}</p>}
      {committed ? (
        <div className="resolved">
          <button type="button" className="link" aria-expanded={showResolved} onClick={() => setShowResolved(!showResolved)}>
            {showResolved ? m.hideResolved : m.showResolved(m.committedFiles(committed))}
          </button>
          {showResolved ? <Changes project={project} job={job} repos={repos} committed /> : null}
        </div>
      ) : null}
    </div>
  );
}
