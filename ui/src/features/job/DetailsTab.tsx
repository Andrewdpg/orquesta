import type { ApprovalEntry } from "../../api";
import { useJob } from "./JobContext";
import { AcceptedBases } from "./AcceptedBases";
import { othersByJob } from "./JobHeader";
import { Observations } from "./Observations";
import { Origins } from "./Origins";
import { cost } from "../../lib/format";
import { humanModel } from "./voice";
import { isScopeEmpty } from "./scopeText";
import { useMessages } from "../../i18n";
import { howLongAgo } from "../home/order";

const Paths = ({ label, paths }: { label: string; paths?: string[] }) =>
  paths?.length ? (
    <p>
      <span className="grey">{label}</span> {paths.map((p) => <code key={p}>{p}</code>)}
    </p>
  ) : null;

/// The job's data as cards: its scope, the jobs it starts from, cost and agent, and what it noticed. The actions of
/// the job close the tab.
export function DetailsTab({ onReopen, onArchive }: { onReopen?: () => void; onArchive: () => void }) {
  const { project, job, scope, readOnly, running, busy: working, d, onAction, onContinue, openScope } = useJob();
  const origins = d?.origins ?? [];
  const busy = working || running;
  const m = useMessages().job;
  const verdict = { pass: m.checkPass, red: m.checkRed, not_run: m.checkNotRun } as const;
  const foreign = d?.foreign ?? [];
  const observations = d?.observations ?? [];
  const checks = d?.checks ?? [];
  const approvals = d?.approvals ?? [];
  const others = othersByJob(foreign);
  const now = Math.floor(Date.now() / 1000);
  const approvalText = (a: ApprovalEntry) => `${a.what === "combination" ? m.approvalPlan : m.approvalOutput(a.what.replace(/^output-/, ""))} ${m.approvalOutcome[a.outcome as keyof typeof m.approvalOutcome] ?? a.outcome}`;
  return (
    <div className="tab-body details-grid">
      <section className="card" aria-label={m.detailsScope}>
        <h3 className="k">{m.detailsScope}</h3>
        {isScopeEmpty(scope) ? <p className="grey">{m.scope.none}</p> : null}
        <Paths label={m.detailsInside} paths={scope.inside} />
        <Paths label={m.detailsOutside} paths={scope.outside} />
        <Paths label={m.detailsContext} paths={scope.context} />
        {readOnly ? null : <button type="button" className="button" onClick={() => openScope()}>{m.detailsScopeEdit}</button>}
      </section>

      {origins.length ? (
        <Origins origins={origins} project={project.id} job={job.job} stage={job.stage} readOnly={readOnly} busy={busy} onAction={onAction} />
      ) : null}

      <section className="card" aria-label={m.detailsChecks}>
        <h3 className="k">{m.detailsChecks}</h3>
        {checks.length ? (
          checks.map((c) => (
            <div className="summary-check" key={c.name}>
              <span>{c.name}</span>
              <span className={`verdict ${c.state}`}>{verdict[c.state]}</span>
            </div>
          ))
        ) : (
          <p className="grey">{m.noChecks}</p>
        )}
        <AcceptedBases project={project.id} job={job.job} baselines={d?.baselines} accepted={d?.accepted_bases ?? []} readOnly={readOnly} busy={busy} onAction={onAction} />
      </section>

      <section className="card" aria-label={m.detailsCost}>
        <h3 className="k">{m.detailsCost}</h3>
        <dl className="facts">
          <dt>{m.detailsCap}</dt><dd>{job.max_cost_usd != null ? cost(job.max_cost_usd) : m.detailsNoCap}</dd>
          <dt>{m.detailsAgent}</dt><dd>{job.harness} · {humanModel(job.model)}</dd>
        </dl>
      </section>

      {approvals.length ? (
        <section className="card" aria-label={m.detailsApprovals}>
          <h3 className="k">{m.detailsApprovals}</h3>
          {approvals.map((a, i) => (
            <p key={i}>
              {approvalText(a)} <span className="grey">· {howLongAgo(a.unix, now)}{a.reason ? ` · «${a.reason}»` : ""}</span>
            </p>
          ))}
          <p className="grey">{m.approvalsSource}</p>
        </section>
      ) : null}

      {observations.length || others.length ? (
        <section className="card" aria-label={m.detailsForeign}>
          <h3 className="k">{m.detailsForeign}</h3>
          <Observations items={observations} />
          {others.map(([task, files, approved]) => (
            <p key={task}>
              {m.foreignFiles(task, files.length)} {files.map((f) => <code key={f}>{f}</code>)}{" "}
              <span className="grey">{approved ? m.foreignApproved : m.foreignUnapproved}</span>
            </p>
          ))}
        </section>
      ) : null}

      {readOnly ? null : (
        <div className="details-actions">
          <span className="grey">{m.detailsActions}</span>
          <button type="button" className="button" disabled={busy} onClick={() => onContinue()}>{m.continueElsewhere}</button>
          {onReopen ? <button type="button" className="button" disabled={busy} onClick={onReopen}>{m.reopenTask}</button> : null}
          <button type="button" className="button broken-text" disabled={busy} onClick={onArchive}>{m.archiveTask}</button>
        </div>
      )}
    </div>
  );
}
