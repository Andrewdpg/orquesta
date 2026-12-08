import { Segmented } from "../../ui/Segmented";
import { useState } from "react";
import type { FileChange, RepoChange } from "../../api";
import { byFolder, messageLabel, toCommit } from "./changes";
import { countsLabel } from "./diff";
import { FileDiffView } from "./FileDiff";
import { useMessages } from "../../i18n";

const PREVIEW = 6;

type Shown = { repo: string; file: string; step?: string };

/// What still needs committing, in two panes: the files grouped by step (or by folder) on the left; on the right the
/// message the steps left, and below it the diff of the file picked. Under «Resolved» (`committed`) only the list of
/// what was already committed, with no message.
export function Changes({ project, job, repos, committed = false }: { project: string; job: string; repos: RepoChange[]; committed?: boolean }) {
  const [copied, setCopied] = useState<string | null>(null);
  const [picked, setPicked] = useState<Shown | null>(null);
  const [folders, setFolders] = useState(false);
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set());
  const m = useMessages().job;
  const groups = toCommit(repos)
    .map((g) => ({ ...g, files: committed ? g.committed : g.pending }))
    .filter((g) => g.files.length);
  if (!groups.length) return null;
  const several = repos.length > 1;
  const total = groups.reduce((n, g) => n + g.files.length, 0);
  const first = groups[0];
  const shown: Shown = picked && groups.some((g) => g.repo.repo === picked.repo && g.files.some((f) => f.file === picked.file))
    ? picked
    : { repo: first.repo.repo, file: first.files[0].file };
  const shownFile = groups.find((g) => g.repo.repo === shown.repo)?.files.find((f) => f.file === shown.file);

  const copy = (itemKey: string, text: string) => {
    void navigator.clipboard
      .writeText(text)
      .then(() => {
        setCopied(itemKey);
        window.setTimeout(() => setCopied((x) => (x === itemKey ? null : x)), 1600);
      })
      .catch(() => setCopied(null));
  };

  // «By step»: each file under the first step that touched it; the diff header lists all of them.
  const byStep = (files: FileChange[]): [string, FileChange[]][] => {
    const by = new Map<string, FileChange[]>();
    for (const f of files) by.set(f.steps[0] ?? "", [...(by.get(f.steps[0] ?? "") ?? []), f]);
    return [...by];
  };

  const row = (repo: string, a: FileChange, label: string) => {
    const on = shown.repo === repo && shown.file === a.file;
    return (
      <li key={a.file}>
        <button type="button" className={`change-file${on ? " on" : ""}`} aria-pressed={on} onClick={() => setPicked({ repo, file: a.file })}>
          <code>{label}</code>
          {a.deleted ? <span className="badge-del">{m.deletedBadge}</span> : a.new ? <span className="badge-new">{m.newBadge}</span> : countsLabel(a.added, a.removed) ? <span className="diff-counts">{countsLabel(a.added, a.removed)}</span> : null}
        </button>
      </li>
    );
  };

  return (
    <section className="changes-section changes-split" aria-label={committed ? m.committedTitle : m.toCommitTitle}>
      <div className="changes-list">
        <div className="changes-list-head">
          <h2>{committed ? m.committedTitle : m.toCommitCount(total)}</h2>
          <Segmented selected={folders} className="seg changes-group" role="group" aria-label={m.groupBy}>
            <button type="button" aria-pressed={!folders} onClick={() => setFolders(false)}>{m.byStep}</button>
            <button type="button" aria-pressed={folders} onClick={() => setFolders(true)}>{m.byFolder}</button>
          </Segmented>
        </div>
        {groups.map(({ repo, files }) => (
          <div key={repo.repo} className="change-repo-list">
            {several ? <h3>{repo.repo}</h3> : null}
            {(folders ? byFolder(files) : byStep(files)).map(([name, inGroup]) => {
              const id = `${repo.repo}:${name}`;
              const all = unfolded.has(id);
              const list = all ? inGroup : inGroup.slice(0, PREVIEW);
              return (
                <div key={id} className="change-group">
                  <p className="change-group-title">
                    {folders ? <code>{name}</code> : name || m.noStep} <span className="grey">· {m.filesInGroup(inGroup.length)}</span>
                  </p>
                  <ul className="changes-files">{list.map((a) => row(repo.repo, a, folders ? a.file.slice(name === "." ? 0 : name.length + 1) : a.file))}</ul>
                  {inGroup.length > PREVIEW ? (
                    <button type="button" className="link-button change-more" onClick={() => setUnfolded(new Set(all ? [...unfolded].filter((x) => x !== id) : [...unfolded, id]))}>
                      {all ? m.fewerFiles : m.moreInGroup(inGroup.length - PREVIEW)}
                    </button>
                  ) : null}
                </div>
              );
            })}
          </div>
        ))}
      </div>

      <div className="changes-detail">
        {committed ? null : (
          <div className="change-repo">
            <h2>{m.commitMessageTitle}</h2>
            {groups.flatMap(({ repo }) =>
              repo.messages.map((note) => {
                const itemKey = `${repo.repo}:${note.step}`;
                const labelText = messageLabel(note, groups.some((g) => g.repo.messages.length > 1) || several);
                return (
                  <div key={itemKey} className="change-message">
                    <div className="change-message-body">
                      {labelText ? <p className="change-step">{several ? `${repo.repo} · ` : ""}{labelText}</p> : null}
                      <pre className="change-message-text">{note.text}</pre>
                    </div>
                    <button type="button" className="button" onClick={() => copy(itemKey, note.text)}>
                      {copied === itemKey ? m.copied : m.copy}
                    </button>
                  </div>
                );
              }),
            )}
            <p className="grey change-hint">{m.commitHint}</p>
          </div>
        )}
        {shownFile ? (
          <div className="diff-pane">
            <div className="diff-pane-head">
              <code>{shownFile.file}</code>
              {shownFile.steps.length ? (
                <span className="grey">
                  {m.touchedBy}{" "}
                  {shownFile.steps.map((st, k) => (
                    <span key={st}>
                      {k ? ", " : null}
                      <button
                        type="button"
                        className="link-button"
                        title={m.diffOfStep(st)}
                        aria-pressed={shown.step === st}
                        onClick={() => setPicked({ ...shown, step: shown.step === st ? undefined : st })}
                      >
                        {st}
                      </button>
                    </span>
                  ))}
                </span>
              ) : null}
            </div>
            <FileDiffView project={project} job={job} repo={shown.repo} file={shown.file} step={shown.step} />
          </div>
        ) : null}
      </div>
    </section>
  );
}
