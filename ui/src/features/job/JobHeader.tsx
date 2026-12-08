import { useState } from "react";
import type { AddAction, Foreign, BaselinesLast } from "../../api";
import { howLongAgo } from "../home/order";
import { Menu } from "../../ui/Menu";
import { ModuleSelect } from "../../ui/ModuleSelect";
import { addLabels } from "./JobForms";
import { intentLabel } from "./journey";
import { ScopeChip, ScopePanel } from "./ScopeEditor";
import { useJob } from "./JobContext";
import type { useJobControls } from "./useJobControls";
import type { useScopeEditor } from "./useScopeEditor";
import { useMessages } from "../../i18n";
import { explainReason } from "../preparation/preparation";
import type { Messages } from "../../i18n/types";

/// One short line; the command's output goes in a collapsed block, not in the sentence.
/// Checks that were already red before the job are the project's problem: named apart, never as the job's red.
function baselinesText(m: Messages["job"], b: BaselinesLast): { text: string; detail: string | null; alreadyRed: string | null } {
  const old = b.already_red ?? [];
  const alreadyRed = old.length ? m.baselinesAlreadyRed(old.map((c) => `«${c.name}»`).join(", ")) : null;
  const oldOutput = old.map((c) => `${m.baselinesAlreadyRedOutput(c.name)}\n${c.tail.trimEnd()}`);
  if (b.state === "pass") return { text: m.baselinesPass, detail: oldOutput.join("\n\n") || null, alreadyRed };
  const { summary, detail } = explainReason(b);
  const reason = `: ${summary}`;
  const text = b.state === "not_met" ? m.baselinesNotMet(reason) : m.baselinesCouldNotRun(reason);
  return { text, detail: [detail, ...oldOutput].filter(Boolean).join("\n\n") || null, alreadyRed };
}

export function othersByJob(foreign: Foreign[]): [string, string[], boolean][] {
  const by = new Map<string, [string, string[], boolean]>();
  for (const a of foreign) {
    const x = by.get(a.task) ?? [a.task, [], a.approved];
    x[1].push(a.file);
    by.set(a.task, x);
  }
  return [...by.values()];
}

export function JobHeader({
  meta,
  tone = "idle",
  controls,
  scopeEditor,
  addable,
  onAdd,
  onOpenLink,
}: {
  meta: string[];
  /** How the status pill reads: waits for the person, runs, or nothing asked. */
  tone?: "attention" | "warn" | "ok" | "idle";
  controls: ReturnType<typeof useJobControls>;
  scopeEditor: ReturnType<typeof useScopeEditor>;
  addable: AddAction[];
  onAdd: (a: AddAction) => void;
  onOpenLink: () => void;
}) {
  const { project, job, readOnly, running, busy, d, steps, decisions, scope, onGo, onContinue } = useJob();
  const actions = !readOnly;
  const stepsLength = steps.length;
  const { module, error, onPause, onStop, onReopen, onArchive } = controls;
  const baselines = d?.baselines;
  const combinationError = d?.combination_error;
  const foreign = d?.foreign ?? [];
  const pendingGrowths = d?.pending_growth;
  const goProject = () => onGo({ route: "project", project: project.id });
  const all = useMessages();
  const m = all.job;
  const intent = intentLabel(job.intent, all.chat.intentNames);
  const labels = addLabels(m);
  const hasMenu = stepsLength > 0 || actions;
  const nowSeconds = Math.floor(Date.now() / 1000);
  const baselinesLine = baselines ? baselinesText(m, baselines) : null;
  const [showOutput, setShowOutput] = useState(false);

  return (
    <>
      <div className="crumbs">
        <button type="button" onClick={goProject}>← {project.name}</button> /{" "}
        <button type="button" onClick={goProject}>{m.tasks}</button>
      </div>
      <div className="head-title">
        <div className="head-text">
          <h1>{job.job}</h1>
          {meta.length > 1 ? <p className="head-meta">{meta.slice(1).join(" · ")}</p> : null}
        </div>
        {meta[0] ? <span className={`pill ${tone}`}>{meta[0]}</span> : null}
        <div className="act">
          {intent ? <span className="intent-tag">{m.intentTag(intent)}</span> : null}
          {actions ? (
            <ModuleSelect
              modules={project.modules}
              value={module}
              onChanged={controls.setModule}
              onCommit={(value) => void controls.commitModule(value)}
              disabled={running || busy}
            />
          ) : null}
          <ScopeChip id="job-scope" scope={scope} open={scopeEditor.open} readOnly={!actions} onOpenChange={scopeEditor.setOpen} />
          {addable.length ? (
            <Menu text={m.addToPlan} labelText={m.addToPlan}>
              {addable.map((action) => (
                <button key={action} type="button" role="menuitem" onClick={() => onAdd(action)}>
                  {labels[action]}
                </button>
              ))}
            </Menu>
          ) : null}
          {actions && onPause ? <button type="button" className="button" onClick={onPause}>{m.verbs.pause}</button> : null}
          {hasMenu ? (
            <Menu>
              {stepsLength ? (
                <button type="button" role="menuitem" onClick={() => onGo({ route: "job", project: project.id, job: job.job, plan: true })}>{m.viewPlan}</button>
              ) : null}
              {actions ? (
                <button type="button" role="menuitem" onClick={() => onContinue()}>{m.continueElsewhere}</button>
              ) : null}
              {actions ? (
                <button type="button" role="menuitem" onClick={onOpenLink}>{m.startFromOther}</button>
              ) : null}
              {actions && onStop ? (
                <button type="button" role="menuitem" className="broken-text" onClick={onStop}>
                  {m.stop}
                </button>
              ) : null}
              {actions && onReopen ? (
                <button type="button" role="menuitem" disabled={busy} onClick={onReopen}>{m.reopenTask}</button>
              ) : null}
              {actions ? (
                <button type="button" role="menuitem" disabled={busy} onClick={onArchive}>
                  {m.archiveTask}
                </button>
              ) : null}
            </Menu>
          ) : null}
        </div>
      </div>
      {scopeEditor.open && actions ? (
        <ScopePanel
          key={scopeEditor.session}
          id="job-scope"
          scope={scope}
          prefill={scopeEditor.prefill}
          openQuestions={decisions}
          busy={busy}
          onSave={scopeEditor.save}
          onClose={() => scopeEditor.setOpen(false)}
        />
      ) : null}
      {baselinesLine && baselines ? (
        <>
          <p className="meta">{m.baselinesLine(baselinesLine.text, howLongAgo(baselines.unix, nowSeconds))}</p>
          {baselinesLine.alreadyRed ? <p className="meta">{baselinesLine.alreadyRed}</p> : null}
          {baselinesLine.detail ? (
            <button type="button" className="link" aria-expanded={showOutput} onClick={() => setShowOutput(!showOutput)}>
              {m.baselinesOutput}
            </button>
          ) : null}
          {baselinesLine.detail && showOutput ? (
            <div className="preparation-output">
              <pre>{baselinesLine.detail}</pre>
            </div>
          ) : null}
        </>
      ) : null}
      {job.rejection ? (
        <p className="notice-line">
          {job.rejection.step
            ? m.rejectedStep(job.rejection.step, job.rejection.reason)
            : m.rejectedStage(job.rejection.reason)}
        </p>
      ) : null}
      {job.interrupted ? <p className="notice-line">{m.interrupted(job.interrupted)}</p> : null}
      {combinationError ? <p className="notice-line">{m.planUnreadable(combinationError)}</p> : null}
      {foreign.length ? <p className="meta">{m.alsoForeign(othersByJob(foreign).map(([task]) => task).join(", "))}</p> : null}
      {pendingGrowths?.map((c) => (
        <p className="notice-line" key={`growth-${c.asked}-${c.why}`}>
          <b>{c.asked}</b> {m.growthAsked(c.steps.join(", "), c.why)}
        </p>
      ))}
      {error ? <p className="notice-line">{error}</p> : null}
    </>
  );
}
