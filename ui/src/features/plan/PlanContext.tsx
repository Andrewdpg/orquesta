import { useState } from "react";
import type { ModelAudit, Map, CombinationStep, ModelPolicy, RunProposer } from "../../api";
import { cost } from "../../lib/format";
import { MapView } from "./MapView";
import { currentLocale, useMessages, msg } from "../../i18n";

function date(unix?: number | null): string {
  if (!unix) return msg().plan.noDate;
  return new Date(unix * 1000).toLocaleString(currentLocale(), { dateStyle: "short", timeStyle: "short" });
}

function minutes(s: number): string {
  const m = msg().plan;
  if (!s) return m.noData;
  const mins = Math.round(s / 60);
  return mins >= 1 ? m.minutes(mins) : m.seconds(s);
}

function currentRun(runs: RunProposer[]): RunProposer | null {
  const closedOnes = runs.filter((c) => c.closed && c.state !== "interrupted");
  return [...closedOnes].reverse().find((c) => !c.name.endsWith("-shape")) ?? [...closedOnes].reverse()[0] ?? null;
}

const state = (c: RunProposer): "interrupted" | "closed" | "open" => (c.state === "interrupted" ? "interrupted" : c.closed ? "closed" : "open");

/// What the plan's right panel shows when no step is selected: where the plan came from, with
/// which models it runs and the research map. A run's prompt opens in this same panel.
export function PlanContext({
  proposer,
  map,
  steps,
  audit,
  policy,
}: {
  proposer: { runs: RunProposer[] } | null | undefined;
  map: Map | null;
  steps: CombinationStep[];
  audit: ModelAudit | null | undefined;
  policy?: ModelPolicy | null;
}) {
  const m = useMessages().plan;
  const [prompt, setPrompt] = useState<RunProposer | null>(null);
  const run = proposer ? currentRun(proposer.runs) : null;
  const earlier = proposer ? proposer.runs.filter((c) => c !== run).reverse() : [];
  const divergence = steps.find((p) => p.divergence?.length || p.map_divergence?.length);
  const focuses: string[] = divergence?.divergence ?? divergence?.map_divergence ?? [];
  const models = Object.entries(audit?.by_model ?? {});

  if (prompt) {
    return (
      <>
        <div className="panel-head">
          <button type="button" className="link" onClick={() => setPrompt(null)}>← {m.back}</button>
          <span />
        </div>
        <div className="k">{m.promptOf(prompt.name)}</div>
        <pre className="prompt">{prompt.prompt}</pre>
      </>
    );
  }

  const runData = (c: RunProposer) => `${date(c.when)} · ${minutes(c.seconds)} · ${c.cost_usd ? cost(c.cost_usd) : m.noCost}`;

  return (
    <>
      <h3>{m.whyThisPlan}</h3>
      {run ? (
        <>
          <div className="k sec-head">{m.proposedBy}</div>
          <p>
            <b>{run.name}</b>
            <br />
            <span className="grey">{runData(run)}</span>
          </p>
          {run.prompt ? <button type="button" className="link" onClick={() => setPrompt(run)}>{m.viewPrompt}</button> : null}
        </>
      ) : null}
      {earlier.length ? (
        <>
          <div className="k sec-head">{m.earlierAttempts}</div>
          {earlier.map((c, i) => (
            <p className="intento" key={`${c.name}-${i}`}>
              <b>{c.name}</b>
              <span className="grey">{m.runStates[state(c)]} · {date(c.when)}</span>
              {c.prompt ? <button type="button" className="link" onClick={() => setPrompt(c)}>{m.viewPrompt}</button> : null}
            </p>
          ))}
        </>
      ) : null}

      {focuses.length ? (
        <>
          <div className="k sec-head">{m.focusesOf(divergence?.name ?? "")}</div>
          <div className="chips">{focuses.map((e) => <span key={e}>{e}</span>)}</div>
        </>
      ) : null}

      {audit ? (
        <>
          <div className="k sec-head">{m.models}</div>
          <div className="chips">{models.map(([model, n]) => <span key={model}>{n}× {model}</span>)}</div>
          {audit.outside_policy ? <p className="broken-text">{m.outsidePolicy}</p> : null}
          {audit.requires_confirmation ? <p>{m.needsConfirmation}</p> : null}
          {audit.notices?.length ? <ul className="questions">{audit.notices.map((a) => <li key={m.modelNotice(a)}>{m.modelNotice(a)}</li>)}</ul> : null}
        </>
      ) : null}
      {policy ? (
        <>
          <div className="k sec-head">{m.modelPolicy}</div>
          <dl className="data">
            {policy.file ? <><dt>{m.file}</dt><dd><code>{policy.file}</code></dd></> : null}
            <dt>{m.source}</dt><dd>{policy.source}</dd>
            <dt>{m.byDefault}</dt><dd>{policy.by_default ?? "—"}</dd>
            <dt>{m.mixing}</dt><dd>{policy.allow_mixing ? m.allowedYes : m.allowedNo}</dd>
          </dl>
          {policy.allowed.length ? (
            <>
              <div className="k">{m.allowedList}</div>
              <div className="chips">{policy.allowed.map((model) => <span key={model}>{model}</span>)}</div>
            </>
          ) : null}
          {policy.require_confirmation.length ? (
            <>
              <div className="k">{m.askConfirmation}</div>
              <div className="chips">{policy.require_confirmation.map((model) => <span key={model}>{model}</span>)}</div>
            </>
          ) : null}
          {policy.error ? <p className="broken-text">{policy.error}</p> : null}
        </>
      ) : null}

      {map ? <MapView map={map} /> : null}
    </>
  );
}
