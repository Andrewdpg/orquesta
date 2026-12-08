import { useState } from "react";
import type { Accepted, BaselinesLast, JobAction } from "../../api";
import { useMessages } from "../../i18n";
import { howLongAgo } from "../home/order";

/// A red baseline check can be accepted for this job (it is not judged again); accepted ones can be taken back.
export function AcceptedBases({
  project,
  job,
  baselines,
  accepted,
  readOnly,
  busy,
  onAction,
}: {
  project: string;
  job: string;
  baselines?: BaselinesLast | null;
  accepted: Accepted[];
  readOnly: boolean;
  busy: boolean;
  onAction: (a: JobAction) => Promise<boolean>;
}) {
  const m = useMessages().job.acceptBase;
  const [note, setNote] = useState("");
  const red = baselines && baselines.state !== "pass" ? baselines.check?.name : undefined;
  const offer = red && !accepted.some((a) => a.check === red) ? red : null;
  if (!offer && !accepted.length) return null;
  const now = Math.floor(Date.now() / 1000);

  return (
    <div className="notice-line" role="status">
      {offer ? (
        <>
          <p>{m.offer(offer)}</p>
          {readOnly ? null : (
            <div className="actions">
              <input value={note} placeholder={m.notePlaceholder} onChange={(e) => setNote(e.target.value)} />
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() => void onAction({ project, job, action: "accept-base", check: offer, note, revoke: false }).then((ok) => ok && setNote(""))}
              >
                {m.accept}
              </button>
            </div>
          )}
        </>
      ) : null}
      {accepted.map((a) => (
        <div key={a.check} className="actions">
          <p>{m.accepted(a.check, a.by, howLongAgo(a.unix, now))}{a.note ? ` ${a.note}` : ""}</p>
          {readOnly ? null : (
            <button
              type="button"
              className="button"
              disabled={busy}
              onClick={() => void onAction({ project, job, action: "accept-base", check: a.check, note: "", revoke: true })}
            >
              {m.revoke}
            </button>
          )}
        </div>
      ))}
    </div>
  );
}
