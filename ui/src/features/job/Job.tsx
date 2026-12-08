import { useEffect, useState } from "react";
import type { JobAction, OperationControl, Operation, Project, Row } from "../../api";
import { JourneyStrip } from "./JourneyStrip";
import { blockedBy } from "./journey";
import { AnswerCard } from "./AnswerCard";
import { WhatNext } from "./WhatNext";
import { NewChain } from "../project/NewChain";
import { shouldOfferScope } from "../decisions/scopeOffer";
import { ScopeAffected } from "./ScopeAffected";
import { pathsMentioned } from "./scopeText";
import { projectStyle } from "../../lib/color";
import type { VisibleFile } from "./artifacts";
import { pendingKey } from "../decisions/pending";
import type { Route } from "../../lib/routes";
import { Artifacts } from "./Artifacts";
import { DecisionBar } from "./DecisionBar";
import { stepTitle } from "../plan/graph";
import { plain, errorText } from "../../lib/format";
import { ChangesTab } from "./ChangesTab";
import { ActivityTab } from "./ActivityTab";
import { DetailsTab } from "./DetailsTab";
import { QuestionsTab } from "./QuestionsTab";
import { FlowTab } from "./FlowTab";
import { JobTabs, type JobTab } from "./JobTabs";
import { toCommit } from "./changes";
import { nodeOfQuestion } from "../decisions/questions";
import type { PartOfOption } from "../chat/partOf";
import { JobHeader } from "./JobHeader";
import { JobForms } from "./JobForms";
import { JobProvider } from "./JobContext";
import { useJobDetail } from "./useJobDetail";
import { useJobControls } from "./useJobControls";
import { useAddStep } from "./useAddStep";
import { useScopeEditor } from "./useScopeEditor";
import { evidenceOf, jobMeta, jobTotals } from "./jobView";
import { useMessages } from "../../i18n";

export function Job({
  project,
  index,
  job,
  operation,
  failure,
  readOnly,
  busy,
  onGo,
  onAction,
  onControlOperation,
  onModule,
  onArchive,
  onContinue,
  origins,
  projects,
}: {
  project: Project;
  index: number;
  job: Row;
  /** The UI operation that runs on this task, if any. */
  operation?: Operation;
  /** The message of this job's latest operation, if it ended in error (e.g. a link that leaves the project). */
  failure?: string;
  readOnly: boolean;
  busy: boolean;
  onGo: (r: Route) => void;
  onAction: (s: JobAction) => Promise<boolean>;
  onControlOperation: (id: string, action: OperationControl) => void;
  onModule: (module: string | null) => Promise<void>;
  onArchive: () => Promise<void>;
  /** Opens the order box with this job already chosen as the origin of the new one, and the intent if one is given. */
  onContinue: (intent?: string) => void;
  /** Workspace jobs this task can start from. */
  origins: PartOfOption[];
  /** Every project of the workspace: the neighbors of this job may be in any of them. */
  projects: Project[];
}) {
  const [journeyOpen, setJourneyOpen] = useState(false);
  const [selection, setSelection] = useState<number | null | undefined>(undefined);
  const [session, setSession] = useState<string | null>(null);
  const [tab, setTab] = useState<JobTab>("flow");
  const [viewing, setViewing] = useState<VisibleFile | null>(null);
  const [selectedPendingKey, setSelectedPendingKey] = useState<string | null>(null);
  const [linking, setLinking] = useState(false);
  const [origin, setOrigin] = useState("");
  const [questionsStep, setQuestionsStep] = useState<number | null>(null);
  const controls = useJobControls({ project, job, operation, onAction, onModule, onArchive, onControlOperation });
  const addStep = useAddStep({ project, job, onAction, onGo });
  const scopeEditor = useScopeEditor({ project, job, onAction });
  const messages = useMessages();
  const m = messages.job;

  const goToQuestions = () => {
    setQuestionsStep(null);
    setTab("questions");
  };

  const openFile = (a: VisibleFile) => {
    setViewing(a);
    setTab("files");
  };

  const detail = useJobDetail({ project, job, operation, selectedPendingKey });
  const { d, lock, running, jobGraph, steps, map, runs, files, g, jobPending, pending, decisions, waitingOnes, blocking, visible } = detail;

  const evidence = evidenceOf(
    pending?.evidence ?? [],
    job.job,
    runs,
    steps,
    files,
    m,
    (stepName, group) => {
      const i = steps.findIndex((p) => p.name === stepName);
      if (i < 0) return;
      setSelection(i);
      setSession(group);
      setTab("flow");
    },
    openFile,
  );
  const meta = jobMeta(messages, job, running, operation, lock, runs, pending?.action);
  const totals = jobTotals(m, job, g.nodes, runs, visible);

  useEffect(() => {
    document.title = `${job.job} · ${project.name} · orquesta`;
  }, [project.name, job.job]);

  const scope = d?.scope ?? {};
  const originViews = d?.origins ?? [];
  const addable = !readOnly && !running && !busy ? (d?.add_actions ?? []) : [];
  const closedOutOfScope = decisions.filter((x) => x.mark === "out_of_scope");
  const offersScope = shouldOfferScope(decisions, scope);
  const goPlan = () => onGo({ route: "job", project: project.id, job: job.job, plan: true });
  const stepFilter =
    questionsStep !== null && steps[questionsStep]
      ? { label: stepTitle(steps[questionsStep]), ids: new Set(decisions.filter((x) => nodeOfQuestion(x.step, steps) === questionsStep).map((x) => x.id)) }
      : null;

  return (
    <JobProvider
      value={{ ...detail, project, job, readOnly, busy, scope, onAction, onGo, onContinue, openFile, openScope: (paths = null) => scopeEditor.openWith(paths), showTab: setTab }}
    >
      <div className="job-screen" style={projectStyle(index)}>
        <div className="job-main">
          <JobHeader
            meta={meta}
            tone={running || job.stage === "approved" || job.stage === "closed" ? "ok" : pending ? (job.stage === "halted" ? "attention" : "warn") : "idle"}
            controls={controls}
            scopeEditor={scopeEditor}
            addable={addable}
            onAdd={addStep.add}
            onOpenLink={() => setLinking(true)}
          />

          <JourneyStrip projects={projects} here={{ project: project.id, job: job.job }} blockedBy={blockedBy(originViews, pending)} onGo={onGo} onAdd={readOnly ? undefined : () => onContinue()} />

          {job.stage === "approved" && d?.answer_path ? <AnswerCard project={project.id} job={job} path={d.answer_path} /> : null}
          {job.stage === "approved" ? (
            <WhatNext project={project} job={job.job} intent={job.intent} readOnly={readOnly} onIntent={(i) => onContinue(i)} onJourney={() => setJourneyOpen(true)} onOther={() => onContinue()} />
          ) : null}
          {journeyOpen ? (
            <NewChain
              project={project}
              after={job.job}
              onClose={() => setJourneyOpen(false)}
              onCreated={(id) => {
                setJourneyOpen(false);
                onGo({ route: "project", project: id });
              }}
            />
          ) : null}

          {failure && !operation && job.stage !== "wait" ? <p className="notice-line">{m.lastFailed(plain(failure))}</p> : null}

          {offersScope ? (
            <div className="notice-line" role="status">
              <p>{m.scope.offerBanner(closedOutOfScope.length)}</p>
              <button
                type="button"
                className="button"
                disabled={busy}
                onClick={() => scopeEditor.openWith({ outside: pathsMentioned(closedOutOfScope.flatMap((x) => [x.question, x.depends])) })}
              >
                {m.scope.offerReview}
              </button>
            </div>
          ) : null}

          <ScopeAffected />

          {originViews.some((o) => o.changed) ? (
            <div className="notice-line" role="status">
              <p>{m.originOutOfDateNotice}</p>
              <button type="button" className="button" onClick={() => setTab("details")}>{m.seeDetails}</button>
            </div>
          ) : null}

          {detail.detail.isError ? <p className="notice-line">{m.detailUnreadable(errorText(detail.detail.error))}</p> : null}

          <JobForms
            linking={linking}
            origin={origin}
            origins={origins}
            projectId={project.id}
            jobName={job.job}
            busy={busy}
            pendingAction={addStep.pendingAction}
            request={addStep.request}
            seenAdd={addStep.seenAdd}
            rejections={job.rejections}
            onSetLinking={setLinking}
            onSetOrigin={setOrigin}
            onLink={(originKey) => {
              const o = origins.find((x) => `${x.project}/${x.job}` === originKey);
              if (!o) return;
              void onAction({
                project: project.id,
                action: "link",
                job: job.job,
                part_of: [{ project: o.project, job: o.job }],
                keep_base: false,
              }).then((succeeded) => {
                if (succeeded) setLinking(false);
              });
            }}
            onSetRequest={addStep.setRequest}
            onSetSeenAdd={addStep.setSeenAdd}
            onAskSteps={(e) => void addStep.ask(e)}
            onCancelAdd={addStep.cancel}
          />

          {jobPending.length > 1 ? (
            <div className="pending-queue" aria-label={m.pendingQueueAria}>
              {jobPending.map((p) => (
                <button key={pendingKey(p)} type="button" className="button" aria-pressed={pending === p} onClick={() => setSelectedPendingKey(pendingKey(p))}>
                  {p.title}
                </button>
              ))}
            </div>
          ) : null}

          {blocking.length ? (
            <button type="button" className="notice-questions" onClick={goToQuestions}>
              {blocking.length === 1 ? m.oneQuestionWaits : m.questionsWait(blocking.length)} →
            </button>
          ) : null}
          {blocking.length && !pending ? null : (
            <DecisionBar
              key={pending ? `${pending.action}-${pending.stage}` : "none"}
              pending={pending}
              readOnly={readOnly}
              busy={busy}
              rejections={job.rejections}
              evidence={evidence}
              lock={lock}
              mapConfirm={d?.map_confirm ?? []}
              blockedBy={blockedBy(originViews, pending)}
              onAction={onAction}
              onReviewPlan={goPlan}
            />
          )}

          <JobTabs
            tab={tab}
            onTab={setTab}
            counts={{
              changes: toCommit(d?.changes ?? []).reduce((n, r) => n + r.pending.length, 0),
              files: visible,
              questions: waitingOnes.length,
            }}
          />

          <div className="job-tab" role="tabpanel" id="job-tabpanel" aria-labelledby={`job-tab-${tab}`}>
            {tab === "flow" ? (
              <FlowTab
                g={g}
                jobGraph={jobGraph}
                map={map}
                totals={totals}
                selection={selection}
                session={session}
                onSelect={(i) => {
                  setSelection(i);
                  setSession(null);
                }}
                onSession={setSession}
                onDismiss={() => setSelection(null)}
                onSeeQuestions={(step) => {
                  setQuestionsStep(step);
                  setTab("questions");
                }}
              />
            ) : null}
            {tab === "activity" ? <ActivityTab /> : null}
            {tab === "changes" ? <ChangesTab project={project.id} job={job.job} repos={d?.changes ?? []} /> : null}
            {tab === "files" ? <Artifacts projectId={project.id} job={job.job} files={files} viewing={viewing} onView={setViewing} /> : null}
            {tab === "questions" ? <QuestionsTab stepFilter={stepFilter} onClearFilter={() => setQuestionsStep(null)} /> : null}
            {tab === "details" ? <DetailsTab onReopen={controls.onReopen} onArchive={controls.onArchive} /> : null}
          </div>
        </div>
      </div>
    </JobProvider>
  );
}
