import type { PreparationProposalData } from "./types";
import { Markdown } from "../../ui/Markdown";
import { useMessages } from "../../i18n";

export function PreparationProposal({
  proposal,
  ready,
  busy,
  saving,
  error,
  proposalErrors,
  onSave,
  onDiscard,
}: {
  proposal: PreparationProposalData;
  ready: boolean;
  busy: boolean;
  /** Saving builds the image first: the person must see that something is going on. */
  saving: boolean;
  /** The save failed: shown next to the button, not at the end of a long page. */
  error: string | null;
  proposalErrors: string[];
  onSave: () => void;
  onDiscard: () => void;
}) {
  const m = useMessages().preparation;
  return (
    <div className="preparation-proposal">
      <div className="preparation-proposal-head">
        <span className="label">{m.proposal}</span>
        <b>{proposal.job}</b>
        {proposal.running ? <small>{m.running}</small> : null}
      </div>
      {proposal.running ? (
        <p className="note">{m.proposalRunning}</p>
      ) : null}
      {proposalErrors.length ? (
        <ul className="preparation-errors">
          {proposalErrors.map((e) => (
            <li key={e} className="notice-line">
              {e}
            </li>
          ))}
        </ul>
      ) : null}
      {proposal.why ? (
        <div className="preparation-why">
          <h4>{m.why}</h4>
          <Markdown text={proposal.why} />
        </div>
      ) : null}
      <div className="actions" hidden={!ready}>
        <button type="button" className="button primary" onClick={onSave} disabled={busy}>
          {saving ? m.saving : m.saveProposal}
        </button>
        <button type="button" className="button broken" onClick={onDiscard} disabled={busy}>
          {m.discard}
        </button>
      </div>
      {saving ? <p className="note" role="status">{m.savingProposal}</p> : null}
      {error ? <p className="notice-line" role="alert">{error}</p> : null}
      <p className="note" hidden={!ready}>
        {m.proposalSaveNote}
      </p>
    </div>
  );
}
