import { errorText } from "./lib/format";
import { useCallback, useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { bootData, isRemote, isReadOnly, fetchWorkspace, fetchProviders, NoWorkspaceError, savedToken, type Operation, type OriginRequest, type Pending } from "./api";
import { ErrorPanel, Orbit } from "./ui/common";
import { Settings } from "./features/project/Settings";
import { Home } from "./features/home/Home";
import { FirstRun } from "./features/home/FirstRun";
import { OpenWorkspace } from "./features/navigation/OpenWorkspace";
import { NewProject } from "./features/project/NewProject";
import { partOfOptions } from "./features/chat/partOf";
import { PlanEditorOverlay } from "./features/plan/PlanEditorOverlay";
import { PlanReview } from "./features/plan/PlanReview";
import { Project } from "./features/project/Project";
import { Job } from "./features/job/Job";
import { NavBar } from "./features/navigation/NavBar";
import { AskPanel } from "./features/chat/AskPanel";
import { Status } from "./features/home/Status";
import { Releases } from "./features/releases/Releases";
import { Login } from "./features/providers/Login";
import { Templates } from "./features/project/Templates";
import { IntentEditor } from "./features/templates/IntentEditor";
import { JourneyPage } from "./features/job/JourneyPage";
import { JourneyEditor } from "./features/templates/JourneyEditor";
import { Providers } from "./features/providers/Providers";
import { projectOf } from "./features/project/project";
import { useLocale, useMessages } from "./i18n";
import { useRoute } from "./lib/useRoute";
import { useActions } from "./features/home/useActions";
import { useProjectActions } from "./features/project/useProjectActions";
import { useJobActions } from "./features/job/useJobActions";
import { usePlanEditor } from "./features/plan/usePlanEditor";

const boot = bootData();
const READ_ONLY = isReadOnly();

export default function App() {
  // Without the token nothing is requested: every request would be a 401.
  if (isRemote() && !savedToken()) return <Login />;
  return <Workspace />;
}

function Workspace() {
  // The server writes its texts in the language of the request: another language, another fetch.
  const locale = useLocale();
  const m = useMessages().app;
  const ask = useMessages().ask;
  const { data, error, isPending, isFetching, dataUpdatedAt, refetch } = useQuery({
    queryKey: ["workspace", locale],
    queryFn: fetchWorkspace,
    ...(boot ? { initialData: boot, initialDataUpdatedAt: Date.now() } : {}),
    // Polling only keeps loaded data fresh: without data, each retry would flash the loading screen.
    refetchInterval: (query) => (query.state.data ? 5000 : false),
    refetchOnWindowFocus: true,
    retry: 1,
  });

  const { path, go: goToRoute } = useRoute();
  const projectId = "project" in path ? path.project : null;
  const [newProject, setNewProject] = useState(false);
  const [openWorkspace, setOpenWorkspace] = useState(false);
  const [initialPartOf, setInitialPartOf] = useState<OriginRequest[] | null>(null);
  const [initialIntent, setInitialIntent] = useState<string | null>(null);
  const [initialTask, setInitialTask] = useState<string | null>(null);
  const [initialProject, setInitialProject] = useState<string | null>(null);
  // The quick question panel: it belongs to the project in view and closes when that changes.
  const [asking, setAsking] = useState(false);
  // Navigating to any screen discards the origin that "Continue in another job" left on home.
  const go = useCallback((r: Parameters<typeof goToRoute>[0]) => { setInitialPartOf(null); setInitialIntent(null); setInitialTask(null); setInitialProject(null); goToRoute(r); }, [goToRoute]);

  const openProject = (id: string) => go({ route: "project", project: id });
  const back = () => go({ route: "home" });

  const { notice, notify, action, launch, launchAndOpen, controlOperation, busy } = useActions(data, openProject);
  const { archiveProject, createProject, createWorktree } = useProjectActions(notify);
  const { archiveJob, changeModule, savePlanIn } = useJobActions(notify);
  const { planEditor, setPlanEditor, editorDirty, createPlan } = usePlanEditor(notify);

  useEffect(() => {
    if (data && projectId && !data.projects.some((p) => p.id === projectId)) go({ route: "home" });
  }, [data, projectId, go]);

  useEffect(() => {
    setAsking(false);
  }, [projectId]);

  useEffect(() => {
    const p = data?.projects.find((x) => x.id === projectId);
    document.title = p ? `${p.name} · orquesta` : data ? `${data.name} · orquesta` : `orquesta · ${m.titleFallback}`;
  }, [data, projectId, m]);

  const openPending = (p: Pending) => p.project && go({ route: "job", project: p.project, job: p.job, plan: false });
  const askToJob = (intent: string, task: string) => { if (!projectId) return; setAsking(false); go({ route: "home" }); setInitialIntent(intent); setInitialTask(task); setInitialProject(projectId); };
  const continueIn = (origin: OriginRequest, intent?: string) => { go({ route: "home" }); setInitialPartOf([origin]); setInitialIntent(intent ?? null); };

  const project = data?.projects.find((p) => p.id === projectId) ?? null;
  const projectIndex = data?.projects.findIndex((p) => p.id === projectId) ?? -1;
  const jobRoute = project && path.route === "job" ? (projectOf(project.jobs).find((t) => t.job === path.job) ?? null) : null;
  const jobSession = path.route === "job" && !path.plan ? jobRoute : null;
  const jobPlan = path.route === "job" && path.plan ? jobRoute : null;
  const operation = project ? data?.operations.find((o) => o.project === project.id && o.state === "running") : undefined;

  // A new installation has no workspace open: that is the first step of the first run, not an error.
  const noWorkspace = !data && error instanceof NoWorkspaceError;
  const providers = useQuery({ queryKey: ["providers"], queryFn: fetchProviders, staleTime: 10_000, enabled: noWorkspace });

  return (
    <div className="app app-bar">
      <NavBar projects={data?.projects ?? []} hasReleases={Boolean(data?.releases.length)} path={path} onGo={go} readOnly={READ_ONLY} onNewProject={() => setNewProject(true)} onOpenWorkspace={() => setOpenWorkspace(true)} />
      <div className="body">
        {data ? <Status fetching={isFetching} failed={Boolean(error)} updatedAt={dataUpdatedAt} readOnly={READ_ONLY} onRefresh={() => void refetch()} /> : null}
        {isPending ? (
          <div className="loading"><Orbit /><b>{m.loading}</b><span>{m.loadingDetail} <code>.orquesta/</code>{m.loadingNoScan}</span></div>
        ) : noWorkspace ? (
          <div className="shell">
            <main className="main paper">
              {path.route === "providers" ? (
                <Providers readOnly={READ_ONLY} />
              ) : (
                <FirstRun providers={providers.data} projects={0} readOnly={READ_ONLY} onGoProviders={() => go({ route: "providers" })} onOpenWorkspace={() => setOpenWorkspace(true)} />
              )}
            </main>
          </div>
        ) : error && !data ? (
          <div className="error-shell"><ErrorPanel error={errorText(error)} onRetry={() => void refetch()} /></div>
        ) : data ? (
          <div className="shell">
            <main className={`main ${project ? "dark" : "paper"}`}>
              {planEditor ? (
                <PlanEditorOverlay
                  editor={planEditor}
                  projects={data.projects}
                  readOnly={READ_ONLY}
                  onDirtyChange={(s) => { editorDirty.current = s; }}
                  onDismiss={() => setPlanEditor(null)}
                  onGoProject={() => { setPlanEditor(null); openProject(planEditor.project.id); }}
                  onSave={async (c) => {
                    const id = await createPlan({
                      project: planEditor.project.id,
                      id: planEditor.planId,
                      ...(planEditor.module ? { module: planEditor.module } : {}),
                      combination: c,
                    });
                    setPlanEditor(null);
                    go({ route: "job", project: planEditor.project.id, job: id, plan: true });
                  }}
                />
              ) : project && jobPlan ? (
                <PlanReview key={jobPlan.job} project={project} index={projectIndex} job={jobPlan} operation={operation} readOnly={READ_ONLY} onGo={go} onAction={action} onSavePlan={(c) => savePlanIn(project.id, jobPlan.job, c)} onArchive={(id) => archiveJob(project.id, id)} />
              ) : project && path.route === "journey" ? (
                <JourneyPage key={path.job} projects={data.projects} index={projectIndex} here={{ project: project.id, job: path.job }} onGo={go} />
              ) : project && jobSession ? (
                <Job key={jobSession.job} project={project} index={projectIndex} job={jobSession} operation={data.operations.find((o) => o.project === project.id && o.job === jobSession.job && o.state === "running")} failure={lastFailure(data.operations, project.id, jobSession.job)} readOnly={READ_ONLY} busy={busy} onGo={go} onAction={action} onControlOperation={controlOperation} onModule={(m) => changeModule(project.id, jobSession.job, m)} onContinue={(intent) => continueIn({ project: project.id, job: jobSession.job }, intent)} origins={partOfOptions(data.projects)} projects={data.projects} onArchive={async () => { await archiveJob(project.id, jobSession.job); openProject(project.id); }} />
              ) : path.route === "providers" ? (
                <Providers readOnly={READ_ONLY} />
              ) : path.route === "releases" ? (
                <Releases releases={data.releases} projects={data.projects} onProject={openProject} />
              ) : project && path.route === "template" && path.kind === "intent" ? (
                <IntentEditor key={path.name} project={project} index={projectIndex} name={path.name} readOnly={READ_ONLY} onGo={go} />
              ) : project && path.route === "template" && path.kind === "journey" ? (
                <JourneyEditor key={path.name} project={project} index={projectIndex} name={path.name} readOnly={READ_ONLY} onGo={go} />
              ) : project && (path.route === "templates" || path.route === "template") ? (
                <Templates project={project} index={projectIndex} readOnly={READ_ONLY} onGo={go} />
              ) : project && path.route === "settings" ? (
                <Settings project={project} index={projectIndex} operation={operation} readOnly={READ_ONLY} workspace={{ name: data.name, context: data.context }} onGo={go} onArchiveProject={() => archiveProject(project.id, back)} onLaunch={launch} />
              ) : project ? (
                <Project projects={data.projects} project={project} index={projectIndex} module={path.route === "project" ? path.module : undefined} operation={operation} readOnly={READ_ONLY} onGo={go} onLaunch={launch} onManualPlan={setPlanEditor} onControlOperation={controlOperation} onCreateWorktree={createWorktree} />
              ) : (
                <Home workspace={data} readOnly={READ_ONLY} onPending={openPending} onControlOperation={controlOperation} onLaunch={launchAndOpen} onManualPlan={setPlanEditor} initialPartOf={initialPartOf ?? undefined} initialIntent={initialIntent ?? undefined} initialTask={initialTask ?? undefined} initialProject={initialProject ?? undefined} onCreateWorktree={createWorktree} onGoProviders={() => go({ route: "providers" })} onOpenWorkspace={() => setOpenWorkspace(true)} />
              )}
            </main>
          </div>
        ) : null}
      </div>
      {project && !asking && !READ_ONLY ? <button type="button" className="ask-fab" aria-label={ask.askLabel} onClick={() => setAsking(true)}>{ask.ask}</button> : null}
      {asking && project && !READ_ONLY ? <AskPanel key={project.id} project={project} onClose={() => setAsking(false)} onConvert={askToJob} /> : null}
      {newProject && data ? <NewProject workspace={data} onClose={() => setNewProject(false)} onCreate={createProject} onCreated={(id) => { setNewProject(false); openProject(id); }} /> : null}
      {openWorkspace ? <OpenWorkspace onClose={() => setOpenWorkspace(false)} /> : null}
      {notice ? <div className="toast">{notice}</div> : null}
    </div>
  );
}

/** The message of the job's latest operation if it ended in error; a later one that did not hides it. */
function lastFailure(operations: Operation[], project: string, job: string): string | undefined {
  const last = operations.filter((o) => o.project === project && o.job === job).sort((a, b) => b.start - a.start)[0];
  return last?.state === "error" ? last.message : undefined;
}
