import { Segmented } from "../../ui/Segmented";
import { useState } from "react";
import type { RunDetail } from "../../api";
import { useJob } from "./JobContext";
import { PromptView, TraceView } from "../chat/Chat";
import { cost, duration } from "../../lib/format";
import { doneSteps, queuedSteps } from "./steps";
import { stepTitle } from "../plan/graph";
import { subagentInfo, subagentLabel } from "./subagents";
import { Drawer } from "../../ui/Drawer";
import { useMessages } from "../../i18n";

type Open = { run: string; view: "prompt" | "trace" };

/// Every run of the job in the order it ran, with what each already knows (state, tools, errors, cost, seconds). The
/// exact prompt and the full trail are behind a button; the narration line is the last thing the run said.
export function ActivityTab() {
  const { project, job, runs: allRuns, steps, files, d, openFile: onViewFile } = useJob();
  const doneNames = doneSteps(job, steps, d?.dag_state ?? null);
  const stepsDone = doneNames.length;
  const projectId = project.id;
  const m = useMessages().job;
  const [open, setOpen] = useState<Open | null>(null);
  const [oneStep, setOneStep] = useState<string | null>(null);
  const names = [...new Set([...allRuns.map((r) => r.step), ...queuedSteps(steps, allRuns, doneNames).map((s) => s.name)])];
  const stepName = (n: string | null) => { const s = steps.find((x) => x.name === n); return s ? stepTitle(s) : (n ?? ""); };
  const only = oneStep && names.includes(oneStep) ? oneStep : null;
  const queued = queuedSteps(steps, allRuns, doneNames).filter((s) => !only || s.name === only);
  const runs = only ? allRuns.filter((r) => r.step === only) : allRuns;
  const tools = allRuns.reduce((n, r) => n + r.tools, 0);
  const errors = allRuns.reduce((n, r) => n + r.errors, 0);
  const stateOf = (r: RunDetail) => (!r.closed ? m.runStateRunning : r.interrupted_reason ? m.runStateInterrupted : m.runStateDone);

  return (
    <div className="tab-body tab-split">
      <div className="tab-main" aria-label={m.activityAria}>
        {names.length > 1 ? (
          <div className="activity-scope">
            <Segmented selected={Boolean(only)} className="seg changes-group" role="group" aria-label={m.activityScope}>
              <button type="button" aria-pressed={!only} onClick={() => setOneStep(null)}>{m.activityAll}</button>
              <button type="button" aria-pressed={Boolean(only)} onClick={() => setOneStep(only ?? names[0])}>{m.activityOne}</button>
            </Segmented>
            {only ? (
              <div className="activity-steps" role="group" aria-label={m.activityOne}>
                {names.map((n) => (
                  <button key={n} type="button" className="chip" aria-pressed={n === only} onClick={() => setOneStep(n)}>{stepName(n)}</button>
                ))}
              </div>
            ) : null}
          </div>
        ) : null}
        {runs.length || queued.length ? null : <p className="grey">{m.activityEmpty}</p>}
        {runs.map((r) => {
          const state = !r.closed ? "running" : r.interrupted_reason ? "interrupted" : r.errors ? "error" : "done";
          return (
            <article key={r.name} className={`act-row ${state}`}>
              <span className={`act-dot ${state}`} role="img" aria-label={stateOf(r)} />
              <div className="act-main">
                <b className="act-title">{subagentLabel(subagentInfo(r))}</b>
                {r.last ? <p className="act-last">{r.last}</p> : null}
              </div>
              <dl className="act-facts">
                <div><dt>{m.numTools}</dt><dd>{r.tools}</dd></div>
                {r.errors ? <div className="bad"><dt>{m.numErrors}</dt><dd>{r.errors}</dd></div> : null}
                <div><dt>{m.numCostTime}</dt><dd>{cost(r.cost_usd)}{r.seconds ? ` · ${duration(r.seconds)}` : ""}</dd></div>
              </dl>
              <div className="act-actions">
                <button type="button" className="button" onClick={() => setOpen({ run: r.name, view: "prompt" })}>{m.runPromptShort}</button>
                <button type="button" className="button" onClick={() => setOpen({ run: r.name, view: "trace" })}>{m.runTraceShort}</button>
              </div>
            </article>
          );
        })}
        {queued.map((s) => (
          <article key={s.name} className="act-row queued">
            <span className="act-dot queued" role="img" aria-label={m.queued} />
            <div className="act-main">
              <b className="act-title">{stepTitle(s)}</b>
              <p className="act-last">{[m.queued, s.session === "new" ? m.queuedNewSession : null, s.depends_on?.length ? m.queuedWaits(s.depends_on.join(", ")) : null].filter(Boolean).join(" · ")}</p>
            </div>
          </article>
        ))}
        {(() => {
          const r = open ? runs.find((x) => x.name === open.run) ?? allRuns.find((x) => x.name === open.run) : null;
          if (!open || !r) return null;
          return (
            <Drawer title={`${subagentLabel(subagentInfo(r))} · ${open.view === "prompt" ? m.runPromptShort : m.runTraceShort}`} closeLabel={m.closePanel} onClose={() => setOpen(null)}>
              {open.view === "prompt" ? <PromptView c={r} steps={steps.filter((s) => s.name === r.step)} job={job} /> : <TraceView c={r} projectId={projectId} job={job} files={files} onViewFile={onViewFile} />}
            </Drawer>
          );
        })()}
      </div>
      <aside className="tab-side" aria-label={m.activityNumbers}>
        <div className="card">
          <h3 className="k">{m.activityNumbers}</h3>
          <dl className="facts">
            <dt>{m.numSteps}</dt><dd>{m.numStepsOf(stepsDone, steps.length)}</dd>
            <dt>{m.numRuns}</dt><dd>{runs.length}</dd>
            <dt>{m.numTools}</dt><dd>{tools}</dd>
            <dt>{m.numErrors}</dt><dd className={errors ? "broken-text" : undefined}>{errors}</dd>
          </dl>
        </div>
      </aside>
    </div>
  );
}
