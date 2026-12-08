import { errorText } from "../../lib/format";
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  acceptPreparation,
  preparation as fetchPreparation,
  type ActionRequest,
  type BaselinesLast,
  type Operation,
  type Project,
} from "../../api";
import { howLongAgo } from "../home/order";
import { explainReason } from "./preparation";
import { ModelSelect } from "../../ui/ModelSelect";
import { DockerfileEditor } from "./DockerfileEditor";
import { ServicesEditor } from "./ServicesEditor";
import { BasesEditor } from "./BasesEditor";
import { PreparationProposal } from "./PreparationProposal";
import { usePreparationDraft } from "./usePreparationDraft";
import { msg, useMessages } from "../../i18n";

function outcome(u: BaselinesLast): string {
  const m = msg().preparation;
  if (u.state === "pass") return m.outcomes.pass;
  if (u.state === "not_met") return m.outcomes.notMet;
  return m.outcomes.couldNotRun;
}

export function Preparation({
  project,
  operation,
  readOnly,
  onLaunch,
}: {
  project: Project;
  operation?: Operation;
  readOnly: boolean;
  onLaunch: (s: ActionRequest) => Promise<unknown>;
}) {
  const m = useMessages().preparation;
  const [harness, setHarness] = useState<"claude" | "opencode" | "agy">("claude");
  const [model, setModel] = useState("");
  const [editing, setEditing] = useState<"dockerfile" | "services" | "baselines" | null>(null);
  const [proposing, setProposing] = useState(false);
  const ran = useRef(false);

  const state = useQuery({
    queryKey: ["preparation", project.id],
    queryFn: () => fetchPreparation(project.id),
    refetchInterval: operation ? 3000 : false,
  });
  const { refetch } = state;
  const rawData = state.data;
  const proposal = rawData?.proposal ?? null;

  const draft = usePreparationDraft({
    projectId: project.id,
    rawData,
    readOnly,
    refetch,
  });

  useEffect(() => {
    if (operation) {
      ran.current = true;
      return;
    }
    if (ran.current) {
      ran.current = false;
      void refetch();
    }
  }, [operation, refetch]);

  async function launch(s: ActionRequest) {
    draft.setError(null);
    draft.setNotice(null);
    try {
      await onLaunch(s);
    } catch (e) {
      draft.setError(errorText(e));
    }
  }

  const busy = readOnly || Boolean(operation) || draft.saving || Boolean(proposal?.running);
  const isBlocked = draft.saving || readOnly;
  const inPreparation =
    operation?.action === "prepare-propose" ||
    operation?.action === "prepare-test" ||
    operation?.action === "recreate-service";
  const servicesError = rawData?.services.error ?? null;
  const baselinesError = rawData?.baselines.error ?? null;
  const declaredItems = new Set((rawData?.services.value ?? []).map((s) => s.name));
  const ready = Boolean(proposal && !proposal.running);
  const lastReason = rawData?.last_run && "reason" in rawData.last_run ? explainReason(rawData.last_run) : null;
  const proposalErrors =
    ready && proposal
      ? [
          ...new Set([
            ...proposal.errors,
            ...(proposal.services.error ? [proposal.services.error] : []),
            ...(proposal.baselines.error ? [proposal.baselines.error] : []),
          ]),
        ]
      : [];

  const saveButton = (
    <div className="actions">
      <button
        type="button"
        className="button primary"
        onClick={async () => {
          if (await draft.save()) setEditing(null);
        }}
        disabled={isBlocked}
      >
        {draft.saving ? m.saving : m.save}
      </button>
    </div>
  );
  const editButton = (key: "dockerfile" | "services" | "baselines") =>
    !readOnly ? (
      <button type="button" className="button" onClick={() => setEditing(editing === key ? null : key)} disabled={draft.saving}>
        {editing === key ? m.close : m.edit}
      </button>
    ) : null;

  return (
    <section id="preparation" className="preparation" aria-label={m.title}>
      <p className="note">{m.intro}</p>

      {state.isPending ? <p className="note">{m.reading}</p> : null}
      {state.error ? (
        <p className="notice-line">
          {m.readError(errorText(state.error))}
        </p>
      ) : null}

      {rawData && rawData.unaccepted.length > 0 ? (
        <div className="notice-line">
          <p>{m.unaccepted(rawData.unaccepted.map((a) => m.pieceNames[a] ?? a).join(", "), m.edit)}</p>
          {!readOnly ? (
            <button
              type="button"
              className="button"
              disabled={isBlocked}
              onClick={() => {
                draft.setError(null);
                acceptPreparation(project.id)
                  .then(() => refetch())
                  .catch((e: unknown) => draft.setError(errorText(e)));
              }}
            >
              {m.acceptVersion}
            </button>
          ) : null}
        </div>
      ) : null}

      {rawData ? (
        <>
          {!readOnly && !proposal && !rawData.dockerfile ? (
            <div className="prep-banner">
              <div>
                <b>{m.notPrepared}</b>
                <p>{m.notPreparedWhy}</p>
              </div>
              <button type="button" className="button primary" onClick={() => setProposing(true)} disabled={busy}>
                {m.proposeByAgent}
              </button>
              <button type="button" className="button" onClick={() => setEditing("dockerfile")} disabled={draft.saving}>
                {m.writeIt}
              </button>
            </div>
          ) : null}

          <div className="prep-cards">
            <section className="prep-card">
              <h3>{m.cardDockerfile}</h3>
              {editing === "dockerfile" ? (
                <>
                  <DockerfileEditor
                    dockerfile={draft.draftValue.dockerfile}
                    isDeclared={rawData.dockerfile}
                    proposed={proposal?.dockerfile}
                    ready={ready}
                    hasProposal={Boolean(proposal)}
                    isBlocked={isBlocked}
                    onChange={draft.changeDockerfile}
                  />
                  {saveButton}
                </>
              ) : (
                <>
                  <pre className="prep-pre">{rawData.dockerfile?.trim() || m.dockerfileNotDeclared}</pre>
                  <p className="note">{m.dockerfileCardHint}</p>
                  {editButton("dockerfile")}
                </>
              )}
            </section>

            <section className="prep-card">
              <h3>{m.titles.services}</h3>
              {(rawData.services.value ?? []).map((sv) => (
                <div key={sv.name} className="prep-item">
                  <b>{sv.name}</b>
                  <span>{sv.host_port ? m.hostPort(sv.host_port) : `${sv.image} · ${sv.port}`}</span>
                </div>
              ))}
              {!(rawData.services.value ?? []).length ? <p className="note">{rawData.services.error ? m.pieceStates.error : m.noServices}</p> : null}
              <p className="note">{m.servicesHint}</p>
              {editButton("services")}
            </section>

            <section className="prep-card">
              <h3>{m.titles.baselines}</h3>
              {(["environment", "checks"] as const).map((kind) => {
                const list = rawData.baselines.value?.[kind] ?? [];
                return list.length ? (
                  <div key={kind} className="prep-group">
                    <span className="note">{kind === "environment" ? m.environmentFirst : m.checksTitle}</span>
                    {list.map((c) => (
                      <div key={c.name} className="prep-item prep-check">
                        <code>{c.command}</code>
                        <span>{c.name}</span>
                      </div>
                    ))}
                  </div>
                ) : null;
              })}
              {!rawData.baselines.value?.environment.length && !rawData.baselines.value?.checks.length ? (
                <p className="note">{rawData.baselines.error ? m.pieceStates.error : m.noChecks}</p>
              ) : null}
              {rawData.baselines.value ? <p className="note">{m.attempts(rawData.baselines.value.attempts)}</p> : null}
              {editButton("baselines")}
            </section>
          </div>

          <div className="setting-row">
            {rawData.last_run ? (
              <span className={`preparation-last ${rawData.last_run.state === "pass" ? "" : "broken"}`}>
                {m.lastTest} <b>{outcome(rawData.last_run)}</b>
                {lastReason ? <> · {lastReason.summary}</> : null} · {howLongAgo(rawData.last_run.unix, Math.floor(Date.now() / 1000))}
              </span>
            ) : (
              <span className="note">{m.noTests}</span>
            )}
            {!readOnly && !proposal ? (
              <button type="button" className="button" onClick={() => setProposing((v) => !v)} disabled={busy}>
                {proposing ? m.cancel : m.proposeWithAgent}
              </button>
            ) : null}
            {!readOnly ? (
              <button type="button" className="button primary" onClick={() => void launch({ project: project.id, action: "prepare-test" })} disabled={busy}>
                {m.test}
              </button>
            ) : null}
          </div>

          {lastReason?.detail ? (
            <div className="preparation-output">
              <span className="note">{m.lastOutput}</span>
              <pre>{lastReason.detail}</pre>
            </div>
          ) : null}

          {proposing && !proposal ? (
            <div className="setting-form">
              <div className="setting-body">
                <div className="field-grid">
                  <label className="field">
                    <span>{m.agent}</span>
                    <select
                      value={harness}
                      onChange={(e) => setHarness(e.target.value === "agy" ? "agy" : e.target.value === "opencode" ? "opencode" : "claude")}
                      disabled={busy}
                    >
                      <option value="claude">claude</option>
                      <option value="opencode">opencode</option>
                      <option value="agy">agy</option>
                    </select>
                  </label>
                  <label className="field">
                    <span>{m.model}</span>
                    <ModelSelect harness={harness} value={model} onChange={setModel} disabled={busy} />
                  </label>
                </div>
                <div className="actions">
                  <button
                    type="button"
                    className="button primary"
                    onClick={() => {
                      setProposing(false);
                      void launch({ project: project.id, action: "prepare-propose", harness, ...(model.trim() ? { model: model.trim() } : {}) });
                    }}
                    disabled={busy}
                  >
                    {m.propose}
                  </button>
                </div>
              </div>
            </div>
          ) : null}

          {inPreparation && operation ? (
            <p className="preparation-operation">
              <span className="pt alive" aria-hidden="true" />
              {operation.title}
              {operation.progress ? ` · ${operation.progress}` : ""}
            </p>
          ) : null}

          {proposal ? (
            <PreparationProposal
              proposal={proposal}
              ready={ready}
              busy={busy}
              saving={draft.saving}
              error={draft.error}
              proposalErrors={proposalErrors}
              onSave={async () => {
                if (await draft.save()) setEditing(null);
              }}
              onDiscard={() => void draft.discard()}
            />
          ) : null}

          {editing === "services" || editing === "baselines" ? (
            <div className="setting-form preparation-form">
              <div className="setting-body">
                {editing === "services" ? (
                  <ServicesEditor
                    draft={draft}
                    view={{ declared: rawData.services.value, proposed: proposal?.services.value, error: servicesError, text: rawData.services.text, ready, hasProposal: Boolean(proposal), isBlocked }}
                    declaredNames={declaredItems}
                    busy={busy}
                    onRecreate={(service) => {
                      if (window.confirm(m.confirmRecreate(service))) {
                        void launch({ project: project.id, action: "recreate-service", service });
                      }
                    }}
                  />
                ) : null}

                {editing === "baselines" ? (
                  <BasesEditor
                    draft={draft}
                    view={{ declared: rawData.baselines.value, proposed: proposal?.baselines.value, error: baselinesError, text: rawData.baselines.text, ready, hasProposal: Boolean(proposal), isBlocked }}
                  />
                ) : null}

                {saveButton}
              </div>
            </div>
          ) : null}
          {draft.error && !proposal ? <p className="notice-line">{draft.error}</p> : null}
          {draft.notice ? <p className="note preparation-notice">{draft.notice}</p> : null}
        </>
      ) : null}
    </section>
  );
}
