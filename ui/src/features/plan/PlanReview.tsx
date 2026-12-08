import { errorText } from "../../lib/format";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { ActionRequest, Stage, Operation, Project, Row } from "../../api";
import { fetchJob } from "../../api";
import { doneSteps } from "../job/steps";
import { pendingOfJob } from "../decisions/pending";
import type { Route } from "../../lib/routes";
import { stageLabel } from "../job/voice";
import { DecisionBar } from "../job/DecisionBar";
import { blockedBy } from "../job/journey";
import { PlanComposer } from "./PlanComposer";
import { PlanContext } from "./PlanContext";
import { useMessages } from "../../i18n";

/**
 * A task's plan, on the same screen as the task. In proposal it is edited, saved, approved
 * or rejected; once it has advanced it opens read-only.
 */
export function PlanReview({
  project,
  index,
  job,
  operation,
  readOnly,
  onGo,
  onAction,
  onSavePlan,
  onArchive,
}: {
  project: Project;
  index: number;
  job: Row;
  operation?: Operation;
  readOnly: boolean;
  onGo: (r: Route) => void;
  onAction: (s: ActionRequest) => Promise<boolean>;
  onSavePlan: (combination: string) => Promise<void>;
  onArchive: (job: string) => Promise<void>;
}) {
  const detail = useQuery({
    queryKey: ["job", project.id, job.job, "review"],
    queryFn: () => fetchJob(project.id, job.job, true),
    refetchInterval: 5000,
  });
  const m = useMessages().plan;
  const [dirty, setDirty] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const d = detail.data;
  const steps = d?.combination?.steps ?? [];
  const audit = d?.audit;
  const toProject = () => onGo({ route: "project", project: project.id });
  const toJob = () => onGo({ route: "job", project: project.id, job: job.job, plan: false });

  if (detail.isError) {
    return (
      <div className="job-screen job-note">
        <p className="notice-line">{m.cannotReadPlan(errorText(detail.error))}</p>
      </div>
    );
  }
  if (!d && detail.isPending) {
    return <div className="job-screen job-note"><p className="grey">{m.readingPlan}</p></div>;
  }
  if (!steps.length) {
    return (
      <div className="job-screen job-note stacked">
        <p className="notice-line">{d?.combination_error ?? m.noSteps}</p>
        <div><button type="button" className="button" onClick={toJob}>{m.backToJob}</button></div>
      </div>
    );
  }

  const stage = d?.row.stage ?? job.stage;
  const inProposal = stage === "proposal";
  const running = Boolean(operation) || Boolean(d?.row.lock);
  const canEdit = !readOnly && !running;
  const finished = doneSteps(d?.row ?? job, steps, d?.dag_state ?? null);
  const pending = pendingOfJob(project, job.job).find((p) => p.action === "approve_combination") ?? null;
  const requires = Boolean(audit?.requires_confirmation || audit?.outside_policy);
  const model = d?.proposer?.model ?? steps.find((p) => p.model)?.model ?? "sonnet";
  const rejection = job.rejection;

  return (
    <PlanComposer
      key={job.job}
      project={project}
      index={index}
      planId={job.job}
      base="."
      model={model}
      initialSteps={steps}
      audit={audit}
      blockedItems={finished}
      mode={canEdit ? "editable" : "read-only"}
      status={inProposal ? m.planToApprove : undefined}
      meta={[
        inProposal ? null : m.planLabel,
        job.module ? m.moduleOf(job.module) : null,
        inProposal ? null : stageLabel(stage as Stage).toLowerCase(),
        canEdit ? null : m.readOnly,
        finished.length ? m.fixedSteps : null,
      ].filter(Boolean).join(" · ")}
      notices={
        <>
          {rejection && inProposal ? <p className="notice-line">{m.rejectedPlan(rejection.reason)}</p> : null}
          {inProposal
            ? d?.pending_growth?.map((c) => (
                <p className="notice-line" key={`${c.asked}-${c.why}`}>
                  <b>{c.asked}</b> {m.asked} {c.steps.join(", ")}: {c.why}
                </p>
              ))
            : null}
          {d?.proposer.previous && inProposal ? (
            <p className="notice-line">{m.grewPlan}</p>
          ) : null}
          {error ? <p className="notice-line">{error}</p> : null}
        </>
      }
      context={<PlanContext proposer={d?.proposer} map={d?.map ?? null} steps={steps} audit={audit} policy={d?.policy} />}
      menu={
        readOnly ? null : (
          <button
            type="button"
            className="button"
            role="menuitem"
            disabled={Boolean(operation)}
            onClick={() => {
              if (!window.confirm(m.confirmArchiveJob(job.job))) return;
              setError(null);
              void onArchive(job.job).then(toProject, (e) => setError(errorText(e)));
            }}
          >
            {m.archiveJob}
          </button>
        )
      }
      bar={
        inProposal && pending ? (
          <DecisionBar
            key={`${pending.action}-${pending.stage}`}
            pending={pending}
            readOnly={readOnly}
            busy={Boolean(operation)}
            rejections={job.rejections}
            plan={{ unsaved: dirty, requiresModels: requires }}
            blockedBy={blockedBy(d?.origins ?? [], pending)}
            onAction={onAction}
            onReviewPlan={() => undefined}
          />
        ) : null
      }
      back={{ text: m.backToJob, onClick: toJob }}
      onGoProject={toProject}
      onDirtyChange={setDirty}
      onSave={onSavePlan}
    />
  );
}
