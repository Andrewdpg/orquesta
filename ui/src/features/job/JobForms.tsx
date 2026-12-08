import type { FormEvent } from "react";
import type { AddAction } from "../../api";
import type { PartOfOption } from "../chat/partOf";
import { useMessages } from "../../i18n";
import type { Messages } from "../../i18n/types";

/// The labels for «Add step», depending on the language received (that of `useMessages().job`).
export function addLabels(m: Messages["job"]): Record<AddAction, string> {
  return { review: m.addReview, fix: m.addFix, followup: m.addFollowup, edit: m.addEdit, agent: m.addAgent };
}

export function JobForms({
  linking,
  origin,
  origins,
  projectId,
  jobName,
  busy,
  pendingAction,
  request,
  seenAdd,
  rejections,
  onSetLinking,
  onSetOrigin,
  onLink,
  onSetRequest,
  onSetSeenAdd,
  onAskSteps,
  onCancelAdd,
}: {
  linking: boolean;
  origin: string;
  origins: PartOfOption[];
  projectId: string;
  jobName: string;
  busy: boolean;
  pendingAction: AddAction | null;
  request: string;
  seenAdd: boolean;
  rejections: number;
  onSetLinking: (v: boolean) => void;
  onSetOrigin: (o: string) => void;
  onLink: (origin: string) => void;
  onSetRequest: (p: string) => void;
  onSetSeenAdd: (v: boolean) => void;
  onAskSteps: (e: FormEvent) => void;
  onCancelAdd: () => void;
}) {
  const m = useMessages().job;
  const labels = addLabels(m);
  return (
    <>
      {linking ? (
        <form
          className="add-form"
          onSubmit={(e) => {
            e.preventDefault();
            onLink(origin);
          }}
        >
          <label>
            <span>{m.partsFrom}</span>
            <select value={origin} onChange={(e) => onSetOrigin(e.target.value)} disabled={busy}>
              <option value="">{m.pickJob}</option>
              {origins
                .filter((o) => !(o.project === projectId && o.job === jobName))
                .map((o) => (
                  <option key={`${o.project}/${o.job}`} value={`${o.project}/${o.job}`}>{o.labelText}</option>
                ))}
            </select>
          </label>
          <button type="submit" className="btn" disabled={busy || !origin}>{m.link}</button>
          <button type="button" className="btn" onClick={() => onSetLinking(false)}>{m.cancel}</button>
        </form>
      ) : null}

      {pendingAction ? (
        <form className="add-form" onSubmit={onAskSteps}>
          {pendingAction === "agent" ? (
            <>
              <label htmlFor="sumar-pedido">{m.whatSteps}</label>
              <textarea
                id="sumar-pedido"
                value={request}
                onChange={(e) => onSetRequest(e.target.value)}
                placeholder={m.agentStepsPlaceholder}
                rows={3}
                autoFocus
                disabled={busy}
              />
            </>
          ) : (
            <label>{m.addingTo(labels[pendingAction].toLowerCase())}</label>
          )}
          {rejections > 0 ? (
            <label className="review-check">
              <input type="checkbox" checked={seenAdd} onChange={(e) => onSetSeenAdd(e.target.checked)} />
              {m.sawDenied(rejections)}
            </label>
          ) : null}
          <div>
            <button
              type="submit"
              className="button primary"
              disabled={busy || (pendingAction === "agent" && !request.trim()) || (rejections > 0 && !seenAdd)}
            >
              {pendingAction === "agent" ? m.askSteps : m.addStep}
            </button>
            <button type="button" className="button" onClick={onCancelAdd}>{m.cancel}</button>
          </div>
        </form>
      ) : null}
    </>
  );
}
