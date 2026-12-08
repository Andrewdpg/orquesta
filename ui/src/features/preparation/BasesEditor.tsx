import type { Baselines } from "./types";
import { baselinesDifferences } from "./preparation";
import { useMessages } from "../../i18n";
import type { Checks, PreparationDraft } from "./usePreparationDraft";
import type { PieceView } from "./ServicesEditor";

export function BasesEditor({ draft, view }: { draft: PreparationDraft; view: PieceView<Baselines> }) {
  const baselines = draft.draftValue.baselines;
  const { declared: declaredOnes, proposed: proposals, error: baselinesError, text: baselinesText, ready, hasProposal, isBlocked } = view;
  const rewrite = draft.rewrite.baselines;
  const { changeBaselines: onChangeBaselines, changeCheck: onChangeCheck, addCheck: onAddCheck, removeCheck: onRemoveCheck } = draft;
  const onRewrite = () => draft.rewritePiece("baselines");
  const m = useMessages().preparation;
  return (
    <div className="preparation-piece">
      <div className="setting-sub">
        <h3>{m.titles.baselines}</h3>
      </div>
      {baselinesError && !rewrite ? (
        <div className="preparation-error">
          <p className="notice-line">{baselinesError}</p>
          <pre>{baselinesText ?? ""}</pre>
          <button type="button" className="button" onClick={onRewrite} disabled={isBlocked}>
            {m.rewrite}
          </button>
        </div>
      ) : (
        <>
          {(["environment", "checks"] as Checks[]).map((kind) => (
            <div className="preparation-list" key={kind}>
              <div className="setting-sub">
                <h4>{m.labels[kind]}</h4>
                <span className="note">{m.kindHints[kind]}</span>
              </div>
              {baselines[kind].map((c, i) => (
                <div className="preparation-check" key={i}>
                  <input
                    value={c.name}
                    onChange={(e) => onChangeCheck(kind, i, { name: e.target.value })}
                    aria-label={m.checkNameLabel(i + 1, m.labels[kind])}
                    placeholder={m.namePlaceholder}
                    disabled={isBlocked}
                  />
                  <input
                    value={c.command}
                    onChange={(e) => onChangeCheck(kind, i, { command: e.target.value })}
                    aria-label={m.checkCommandLabel(i + 1, m.labels[kind])}
                    placeholder={m.commandPlaceholder}
                    disabled={isBlocked}
                  />
                  <button type="button" className="icon-btn broken" onClick={() => onRemoveCheck(kind, i)} disabled={isBlocked} title={m.removeCheck}>
                    ×
                  </button>
                </div>
              ))}
              <button type="button" className="button" onClick={() => onAddCheck(kind)} disabled={isBlocked}>
                {m.addKind[kind]}
              </button>
            </div>
          ))}

          <label className="field">
            <span>{m.labels.guidelines}</span>
            <textarea
              value={baselines.guidelines.join("\n")}
              onChange={(e) => onChangeBaselines({ guidelines: e.target.value.split("\n").map((l) => l.trim()).filter(Boolean) })}
              placeholder={"AGENTS.md\ndocs/lineamientos/"}
              disabled={isBlocked}
            />
            <small>{m.guidelinesHint}</small>
          </label>

          <label className="field">
            <span>{m.labels.attempts}</span>
            <input
              value={String(baselines.attempts)}
              onChange={(e) => onChangeBaselines({ attempts: Number(e.target.value) || 0 })}
              inputMode="numeric"
              disabled={isBlocked}
            />
            <small>{m.attemptsHint}</small>
          </label>

          {ready && hasProposal ? (
            <div className="preparation-diff">
              <span className="note">{m.differenceFromDeclared}</span>
              {proposals == null ? (
                <p className="note">{m.proposalMissingFile("baselines.yaml")}</p>
              ) : baselinesDifferences(declaredOnes, proposals).length ? (
                <ul>
                  {baselinesDifferences(declaredOnes, proposals).map((d) => (
                    <li key={d}>{d}</li>
                  ))}
                </ul>
              ) : (
                <p className="note">{m.noChange}</p>
              )}
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}
