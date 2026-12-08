import type { ActionRequest, OperationControl, Stage, Operation, Project as ProjectData } from "../../api";
import { projectStyle } from "../../lib/color";
import { pendingOf } from "../decisions/pending";
import { projectOf } from "./project";
import { groupByModule, jobsOrder } from "../home/order";
import { preparationIndicators } from "../preparation/preparation";
import type { Route } from "../../lib/routes";
import { stageLabel, pendingPhrase } from "../job/voice";
import { PromptBox, type PlanManualArgs } from "../chat/PromptBox";
import { Menu } from "../../ui/Menu";
import { howLongAgo } from "../home/order";
import { useMessages } from "../../i18n";
import { mainOf } from "../navigation/tree";
import { NewWorktree } from "./NewWorktree";
import { OutsideLinks } from "./OutsideLinks";
import { useState } from "react";
import { component } from "../job/journey";

/// The pastel of a stage's chip: done is green, waiting for the person amber, stopped red.
const STAGE_TONE: Partial<Record<Stage, string>> = { approved: "ok", closed: "ok", proposal: "warn", wait: "warn", paused: "warn", halted: "attention" };

export function Project({
  projects,
  project,
  index,
  module,
  operation,
  readOnly,
  onGo,
  onLaunch,
  onManualPlan,
  onControlOperation,
  onCreateWorktree,
}: {
  projects: ProjectData[];
  project: ProjectData;
  index: number;
  module?: string;
  operation?: Operation;
  readOnly: boolean;
  onGo: (r: Route) => void;
  onLaunch: (s: ActionRequest) => Promise<unknown>;
  onManualPlan: (args: PlanManualArgs) => void;
  onControlOperation: (id: string, action: OperationControl, reason?: string) => void;
  onCreateWorktree: (project: string, branch: string, base?: string) => Promise<string>;
}) {
  const m = useMessages().project;
  const [newWorktree, setNewWorktree] = useState(false);
  const [grouped, setGrouped] = useState(false);
  const [showClosed, setShowClosed] = useState(false);
  const jobs = projectOf(project.jobs).filter((t) => !module || t.module === module);
  const names = new Set(jobs.map((t) => t.job));
  const pending = pendingOf(project.pending).filter((p) => names.has(p.job));
  // One list; grouping by module is the person's choice, and only makes sense with more than one module.
  const canGroup = !module && project.modules.length > 1;
  const withGroups = canGroup && grouped;
  const groups = withGroups ? groupByModule(jobs) : [{ module: null, jobs }];
  const openItem = (job: string) => onGo({ route: "job", project: project.id, job, plan: false });
  // Preparation lives in Settings; only small indicators that point there remain here.
  const goToPreparation = () => {
    onGo({ route: "settings", project: project.id });
    setTimeout(() => document.getElementById("preparation")?.scrollIntoView({ behavior: "smooth", block: "start" }), 50);
  };
  const indicators = preparationIndicators(project.notices ?? [], project.preparation?.last_run ?? null);

  const notices: string[] = [];
  const reads = [...project.jobs, ...project.pending, ...project.activity].flatMap((x) => ("error" in x && x.error ? [x.error] : []));
  if (reads.length) notices.push(m.readError([...new Set(reads)].join(" · ")));

  const journeySize = (job: string) => component(projects, { project: project.id, job }).length;
  const now = Math.floor(Date.now() / 1000);
  // «Changed»: when the job's folder last changed (the engine tells it), or what its own data tells.
  const changed = (t: (typeof jobs)[number]) => {
    if (t.in_progress) return m.now;
    const unix = Math.max(t.changed_unix, t.approval?.unix ?? 0, t.rejection?.unix ?? 0, t.lock?.from ?? 0);
    return unix ? howLongAgo(unix, now) : "";
  };
  const row = (t: (typeof jobs)[number], verb: string, broken: boolean, idle = false) => (
    <button key={t.job} type="button" className={`job${broken ? " broken" : ""}${idle ? " idle" : ""}`} onClick={() => openItem(t.job)}>
      <span className="t">
        {t.job}
        {journeySize(t.job) > 1 ? <span className="chain" title={m.inJourney(journeySize(t.job))}>⛓ {journeySize(t.job)}</span> : null}
      </span>
      <span className={`stage${broken ? " broken" : ""}`}>
        {t.in_progress ? <span className="pt alive" aria-hidden="true" /> : null}
        <span className={`pill ${STAGE_TONE[t.stage as Stage] ?? ""}`}>{stageLabel(t.stage as Stage)}</span>
        {t.out_of_date?.length ? <span className="d broken">{m.outOfDate(t.out_of_date.join(", "))}</span> : null}
      </span>
      <span className="d">{t.module ?? ""}</span>
      <span className="d">{changed(t)}</span>
      <small>{verb}</small>
    </button>
  );
  const anyChain = jobs.some((t) => journeySize(t.job) > 1);
  const table = (g: { jobs: typeof jobs }) => {
    const { waitingOnes, runningItems, closedOnes } = jobsOrder(g.jobs, pending);
    return (
      <>
        {waitingOnes.map((t) => {
          const f = pendingPhrase(pending.find((p) => p.job === t.job)!);
          return row(t, f.verb, f.broken);
        })}
        {runningItems.map((t) => row(t, m.view, false))}
        {closedOnes.length ? (
          <>
            <button type="button" className="closed-toggle" aria-expanded={showClosed} onClick={() => setShowClosed(!showClosed)}>
              {showClosed ? "▾" : "▸"} {m.closedCount(closedOnes.length)}
            </button>
            {showClosed ? closedOnes.map((t) => row(t, m.view, false, true)) : null}
          </>
        ) : null}
      </>
    );
  };

  return (
    <div className="home project" style={projectStyle(index)}>
      <div className="home-col">
        <div className="head">
          <span className="pt grande" aria-hidden="true" />
          <h1>{project.name}</h1>
          {indicators.length ? (
            <span className="indicators">
              {indicators.map((i) => (
                <button key={i.itemKey} type="button" className={`indicator${i.broken ? " broken" : ""}`} title={m.indicatorTitle(i.detail)} onClick={goToPreparation}>
                  <span aria-hidden="true">{i.icon}</span>{i.text}
                </button>
              ))}
            </span>
          ) : (
            <span className="indicator ready">{m.environmentReady}</span>
          )}
          <span className="head-actions">
            {!readOnly && !project.error ? (
              <Menu text={m.newMenu} labelText={m.newLabel}>
                <button type="button" role="menuitem" onClick={() => setNewWorktree(true)}>
                  {m.newWorktree}<small>{m.newWorktreeShort}</small>
                </button>
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => onManualPlan({ project, module: module ?? null, planId: "", base: ".", model: project.default_model })}
                >
                  {m.manualPlanItem}<small>{m.manualPlanHint}</small>
                </button>
              </Menu>
            ) : null}
            {!project.error ? (
              <button type="button" className="button" onClick={() => onGo({ route: "templates", project: project.id })}>{m.templates}</button>
            ) : null}
            <button type="button" className="settings-go" aria-label={m.projectSettings} title={m.settings} onClick={() => onGo({ route: "settings", project: project.id })}>
              ⚙
            </button>
          </span>
        </div>
        {project.worktree ? <WorktreeLine projects={projects} project={project} onGo={onGo} /> : null}
        {module ? (
          <p className="sub crumb">
            <button type="button" onClick={() => onGo({ route: "project", project: project.id })}>{project.name}</button> / {m.moduleLabel} {module}
          </p>
        ) : null}

        {project.error ? (
          <p className="notice-line">
            {m.unreadable(project.name, project.error)}<code>{project.root}</code>{m.manifestHint}
          </p>
        ) : (
          <>
            {notices.map((a) => <p key={a} className="notice-line">{a}</p>)}
            <OutsideLinks project={project.id} readOnly={readOnly} />

            {operation ? (
              <div className="in-progress">
                <span className="pt alive" aria-hidden="true" />
                <span>{operation.title}{operation.progress ? ` · ${operation.progress}` : ""}</span>
                {!readOnly && operation.can_pause ? <button type="button" onClick={() => onControlOperation(operation.id, "pause")}>{m.pause}</button> : null}
                {!readOnly && operation.can_stop ? (
                  <button type="button" className="broken" onClick={() => { if (window.confirm(m.confirmStop)) onControlOperation(operation.id, "stop"); }}>
                    {m.stop}
                  </button>
                ) : null}
              </div>
            ) : null}

            <PromptBox
              key={`${project.id}/${module ?? ""}`}
              projects={projects}
              project={project.id}
              module={module ?? null}
              onLaunch={onLaunch}
              onManualPlan={onManualPlan}
              readOnly={readOnly}
              onCreateWorktree={onCreateWorktree}
              compact
            />

            <section className="job-table" aria-label={m.jobsLabel}>
              {anyChain || canGroup ? (
                <div className="job-tools">
                  {anyChain ? <span>{m.chainLegend}</span> : null}
                  {canGroup ? (
                    <label className="group-switch">
                      {m.groupByModule}
                      <input type="checkbox" role="switch" checked={grouped} onChange={(e) => setGrouped(e.target.checked)} />
                    </label>
                  ) : null}
                </div>
              ) : null}
              <div className="job-head" aria-hidden="true">
                <span>{m.colJob}</span><span>{m.colStage}</span><span>{m.colModule}</span><span>{m.colChanged}</span><span />
              </div>
              {groups.map((g) => (
                <div key={g.module ?? "no-module"} className="jobs">
                  {withGroups ? <h2>{g.module ?? m.noModule}</h2> : null}
                  {table(g)}
                </div>
              ))}
            </section>
          </>
        )}
      </div>
      {newWorktree ? (
        <NewWorktree
          project={project}
          onClose={() => setNewWorktree(false)}
          onCreate={onCreateWorktree}
          onCreated={(id) => { setNewWorktree(false); onGo({ route: "project", project: id }); }}
        />
      ) : null}
    </div>
  );
}

/// Where a worktree comes from: its main project (a link when it is in the workspace) and its branch.
function WorktreeLine({ projects, project, onGo }: { projects: ProjectData[]; project: ProjectData; onGo: (r: Route) => void }) {
  const m = useMessages().project;
  const main = mainOf(projects, project);
  const w = project.worktree;
  if (!w) return null;
  return (
    <p className="sub crumb">
      {main ? (
        <>
          {m.worktreeOf} <button type="button" onClick={() => onGo({ route: "project", project: main.id })}>{main.name}</button>
        </>
      ) : (
        m.worktreeOutside(w.of)
      )}{" "}
      · <span className="branch">{m.branch(w.branch)}</span>
    </p>
  );
}
