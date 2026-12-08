import { useQuery } from "@tanstack/react-query";
import { fetchProviders, type OperationControl, OriginRequest, Pending, Workspace, ActionRequest } from "../../api";
import { projectStyle } from "../../lib/color";
import { globalPending } from "../decisions/pending";
import { howLongAgo, recents } from "./order";
import { homeSummary, greeting } from "../job/voice";
import { PromptBox, type PlanManualArgs } from "../chat/PromptBox";
import { QueueRow } from "./QueueRow";
import { FirstRun } from "./FirstRun";
import { setupState } from "./firstRun";
import { useMessages } from "../../i18n";

export function Home({
  workspace,
  readOnly,
  onPending,
  onControlOperation,
  onLaunch,
  onManualPlan,
  initialPartOf,
  initialIntent,
  initialTask,
  initialProject,
  onCreateWorktree,
  onGoProviders,
  onOpenWorkspace,
}: {
  workspace: Workspace;
  readOnly: boolean;
  onPending: (p: Pending) => void;
  onControlOperation: (id: string, action: OperationControl, reason?: string) => void;
  onLaunch: (s: ActionRequest) => Promise<unknown>;
  onManualPlan: (args: PlanManualArgs) => void;
  initialPartOf?: OriginRequest[];
  /** The intent chip already chosen, when arriving from «What next?». */
  initialIntent?: string;
  /** The task already written, when arriving from the quick question. */
  initialTask?: string;
  /** The project the box starts in, when arriving from the quick question. */
  initialProject?: string;
  onCreateWorktree: (project: string, branch: string, base?: string) => Promise<string>;
  onGoProviders: () => void;
  onOpenWorkspace: () => void;
}) {
  const providers = useQuery({ queryKey: ["providers"], queryFn: fetchProviders, staleTime: 10_000 });
  const nowSeconds = Math.floor(Date.now() / 1000);
  const m = useMessages().home;
  const { projects, operations } = workspace;
  const index = (id: string) => projects.findIndex((p) => p.id === id);
  const waitingOnes = globalPending(projects);
  // The order of pendientesGlobales does not guarantee the blocked ones first; stable sort.
  waitingOnes.sort((a, b) => Number(b.stage === "halted") - Number(a.stage === "halted"));
  const running = operations.filter((o) => o.state === "running");
  const past = recents(projects, operations, nowSeconds);
  if (!readOnly && setupState(providers.data, projects.length).needed) {
    return <FirstRun providers={providers.data} projects={projects.length} readOnly={readOnly} onGoProviders={onGoProviders} onOpenWorkspace={onOpenWorkspace} />;
  }
  const brokenItems = projects.filter((p) => p.error);

  return (
    <div className="home home-split">
      <section className="home-main">
        <div>
          <h1>{greeting(new Date().getHours())}</h1>
          <p className="sub">{homeSummary(waitingOnes.length, running.length)}</p>
          {brokenItems.length ? (
            <p className="sub notice-project">
              {brokenItems.length === 1
                ? m.unreadableOne(brokenItems[0].name)
                : m.unreadableMany(brokenItems.map((p) => p.name).join(", "))}
            </p>
          ) : null}
        </div>

        <PromptBox
          key={`${initialPartOf?.map((o) => `${o.project}/${o.job}`).join(",") ?? ""}|${initialIntent ?? ""}|${initialProject ?? ""}|${initialTask ?? ""}`}
          initialPartOf={initialPartOf}
          initialIntent={initialIntent}
          initialTask={initialTask}
          initialProject={initialProject}
          projects={projects}
          onLaunch={onLaunch}
          onManualPlan={onManualPlan}
          readOnly={readOnly}
          onCreateWorktree={onCreateWorktree}
        />
      </section>

      <aside className="home-aside" aria-label={m.status}>
        {waitingOnes.length ? (
          <section>
            <h2>{m.waiting} · {waitingOnes.length}</h2>
            <div className="home-list">
              {waitingOnes.map((p) => (
                <QueueRow key={`${p.project}-${p.job}-${p.action}`} pending={p} projectName={p.projectLabel} onOpen={() => onPending(p)} />
              ))}
            </div>
          </section>
        ) : null}

        {running.length ? (
          <section>
            <h2>{m.running} · {running.length}</h2>
            <div className="home-list">
              {running.map((o) => (
                <div key={o.id} className="run-card" style={projectStyle(index(o.project))}>
                  <span className="run-dot" />
                  <div className="run-text">
                    <div className="wait-title">{o.title}</div>
                    <div className="wait-sub">{o.project_name}{o.progress ? ` · ${o.progress}` : ` · ${howLongAgo(o.start, nowSeconds)}`}</div>
                  </div>
                  {!readOnly && o.can_pause ? (
                    <button type="button" className="action-row" onClick={() => onControlOperation(o.id, "pause")}>
                      {m.pause}
                    </button>
                  ) : null}
                </div>
              ))}
            </div>
          </section>
        ) : null}

        {past.length ? (
          <section>
            <h2>{m.past}</h2>
            {past.map((r) => (
              <div key={`${r.project}-${r.unix}-${r.text}`} className={`recent${r.broken ? " broken" : ""}`}>
                <span className="pt" style={projectStyle(projects.findIndex((p) => p.name === r.project))} />
                {r.project}: {r.text} · {howLongAgo(r.unix, nowSeconds)}
              </div>
            ))}
          </section>
        ) : null}
      </aside>
    </div>
  );
}
