import type { ActionRequest, OriginView } from "../../api";
import { useMessages } from "../../i18n";
import { howLongAgo } from "../home/order";
import { canRework, keepRequest, reopenOriginRequest, reworkRequest } from "./origins";

const SHOWN = 3;

/// A file of an origin as the project sees it: the path from the origin's own root, not from the disk.
const shownPath = (root: string, f: string) => (f.startsWith(`${root}/`) ? f.slice(root.length + 1) : f);

/// The jobs this one starts from: what its steps receive of each, read-only, and, when an origin was
/// approved again after the job took it, the two answers. Nothing runs until the person picks one.
export function Origins({
  origins,
  project,
  job,
  stage,
  readOnly,
  busy,
  onAction,
}: {
  origins: OriginView[];
  project: string;
  job: string;
  stage: string;
  readOnly: boolean;
  busy: boolean;
  onAction: (s: ActionRequest) => Promise<boolean>;
}) {
  const m = useMessages().job;
  if (!origins.length) return null;
  const now = Math.floor(Date.now() / 1000);
  return (
    <section className="card" aria-label={m.originsTitle}>
      <h3 className="k">{m.originsTitle}</h3>
      {origins.map((o) => (
        <div key={`${o.project}/${o.job}`} className="origin">
          <p>
            {m.originPartOf} <b>{o.job}</b>
            {o.seen ? <span className="grey"> ({m.originApproved(howLongAgo(o.seen, now))})</span> : null}
          </p>
          {!o.accessible ? <p className="notice-line">{m.originUnreadable(o.root)}</p> : null}
          {o.changed ? (
            <>
              <p className="origin-stale"><b>{m.originStale}</b> {m.originStaleWhy}</p>
              {readOnly ? null : (
                <div className="actions">
                  {canRework(stage) ? (
                    <button type="button" className="button primary" disabled={busy} onClick={() => void onAction(reworkRequest(project, job))}>
                      {m.originRework}
                    </button>
                  ) : null}
                  <button type="button" className="button" disabled={busy} onClick={() => void onAction(keepRequest(project, job, o))}>
                    {m.originKeep}
                  </button>
                </div>
              )}
            </>
          ) : null}
          {o.accessible ? <p className="grey">{m.originReceives(o.files.length, o.notes.length)}</p> : null}
          {o.files.length ? (
            <ul className="changes-files">
              {o.files.slice(0, SHOWN).map((f) => (
                <li key={f}>
                  <code>{shownPath(o.root, f)}</code>
                  <span className="grey"> · {m.originReadOnly}</span>
                </li>
              ))}
              {o.files.length > SHOWN ? <li className="grey">{m.moreInGroup(o.files.length - SHOWN)}</li> : null}
            </ul>
          ) : null}
          {o.accessible && !readOnly ? (
            <button
              type="button"
              className="link-button"
              disabled={busy}
              onClick={() => {
                if (window.confirm(m.originReopenConfirm(o.job, job))) void onAction(reopenOriginRequest(o, m.originReopenReason(job)));
              }}
            >
              {m.originReopen}
            </button>
          ) : null}
        </div>
      ))}
    </section>
  );
}
