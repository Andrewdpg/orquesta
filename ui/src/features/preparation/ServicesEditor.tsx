import type { Service } from "./types";
import { servicesDifferences } from "./preparation";
import { useMessages } from "../../i18n";
import type { PreparationDraft } from "./usePreparationDraft";

/// What the screen knows about the piece besides the draft: the declared and proposed values, the parse error and the state.
export type PieceView<T> = { declared: T | null | undefined; proposed: T | null | undefined; error: string | null; text: string | null | undefined; ready: boolean; hasProposal: boolean; isBlocked: boolean };

export function ServicesEditor({
  draft,
  view,
  declaredNames,
  busy,
  onRecreate,
}: {
  draft: PreparationDraft;
  view: PieceView<Service[]>;
  declaredNames: Set<string>;
  busy: boolean;
  onRecreate: (service: string) => void;
}) {
  const services = draft.draftValue.services;
  const { declared: declaredItems, proposed: proposedItems, error: servicesError, text: servicesText, ready, hasProposal, isBlocked } = view;
  const rewrite = draft.rewrite.services;
  const dirty = draft.dirty.services;
  const { changeService: onChangeService, addService: onAddService, removeService: onRemoveService, changeFile: onChangeFile, addFile: onAddFile, removeFile: onRemoveFile } = draft;
  const onRewrite = () => draft.rewritePiece("services");
  const m = useMessages().preparation;
  return (
    <div className="preparation-piece">
      <div className="setting-sub">
        <h3>{m.titles.services}</h3>
      </div>
      {servicesError && !rewrite ? (
        <div className="preparation-error">
          <p className="notice-line">{servicesError}</p>
          <pre>{servicesText ?? ""}</pre>
          <button type="button" className="button" onClick={onRewrite} disabled={isBlocked}>
            {m.rewrite}
          </button>
        </div>
      ) : (
        <>
          {services.map((s, i) => (
            <div className="preparation-service" key={i}>
              <div className="preparation-service-head">
                <b>{s.name || m.unnamedService}</b>
                <div className="preparation-service-tools">
                  {declaredNames.has(s.name) ? (
                    <button
                      type="button"
                      className="button"
                      disabled={busy || dirty || hasProposal}
                      title={dirty || hasProposal ? m.saveToRecreate : m.recreateDeclared}
                      onClick={() => onRecreate(s.name)}
                    >
                      {m.recreate}
                    </button>
                  ) : null}
                  <button type="button" className="icon-btn broken" onClick={() => onRemoveService(i)} disabled={isBlocked} title={m.removeService}>
                    ×
                  </button>
                </div>
              </div>
              <div className="field-grid">
                <label className="field">
                  <span>{m.labels.name}</span>
                  <input value={s.name} onChange={(e) => onChangeService(i, { name: e.target.value })} disabled={isBlocked} />
                </label>
                <label className="field">
                  <span>{m.labels.image}</span>
                  <input value={s.image} onChange={(e) => onChangeService(i, { image: e.target.value })} disabled={isBlocked} />
                </label>
                <label className="field">
                  <span>{m.labels.command}</span>
                  <input
                    value={s.command ?? ""}
                    onChange={(e) => onChangeService(i, { command: e.target.value || null })}
                    disabled={isBlocked}
                    placeholder="sh -c …"
                  />
                </label>
                <label className="field">
                  <span>{m.labels.port}</span>
                  <input
                    value={String(s.port)}
                    onChange={(e) => onChangeService(i, { port: Number(e.target.value) || 0 })}
                    inputMode="numeric"
                    disabled={isBlocked}
                  />
                </label>
                <label className="field">
                  <span>{m.labels.environment}</span>
                  <input
                    value={s.environment.join(", ")}
                    onChange={(e) =>
                      onChangeService(i, {
                        environment: e.target.value
                          .split(",")
                          .map((v) => v.trim())
                          .filter(Boolean),
                      })
                    }
                    disabled={isBlocked}
                    placeholder={m.envPlaceholder}
                  />
                </label>
                <label className="field">
                  <span>{m.labels.restore}</span>
                  <input value={s.restore ?? ""} onChange={(e) => onChangeService(i, { restore: e.target.value || null })} disabled={isBlocked} />
                </label>
              </div>
              <div className="preparation-files">
                <span className="note">{m.labels.files}</span>
                {s.files.map((a, j) => (
                  <div className="preparation-file" key={j}>
                    <input
                      value={a.from}
                      onChange={(e) => onChangeFile(i, j, { from: e.target.value })}
                      aria-label={m.fromFile(j + 1, s.name)}
                      placeholder={m.fromPlaceholder}
                      disabled={isBlocked}
                    />
                    <input
                      value={a.to}
                      onChange={(e) => onChangeFile(i, j, { to: e.target.value })}
                      aria-label={m.toFile(j + 1, s.name)}
                      placeholder={m.toPlaceholder}
                      disabled={isBlocked}
                    />
                    <button type="button" className="icon-btn broken" onClick={() => onRemoveFile(i, j)} disabled={isBlocked} title={m.removeFile}>
                      ×
                    </button>
                  </div>
                ))}
                <button type="button" className="button" onClick={() => onAddFile(i)} disabled={isBlocked}>
                  {m.addFile}
                </button>
              </div>
            </div>
          ))}
          <button type="button" className="button add-card" onClick={onAddService} disabled={isBlocked}>
            {m.addService}
          </button>
          {ready && hasProposal ? (
            <div className="preparation-diff">
              <span className="note">{m.differenceFromDeclared}</span>
              {proposedItems == null ? (
                <p className="note">{m.proposalMissingFile("services.yaml")}</p>
              ) : servicesDifferences(declaredItems, proposedItems).length ? (
                <ul>
                  {servicesDifferences(declaredItems, proposedItems).map((d) => (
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
