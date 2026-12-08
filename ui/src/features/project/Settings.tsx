import { useState } from "react";
import type { ActionRequest, Operation, Project } from "../../api";
import { projectStyle } from "../../lib/color";
import type { Route } from "../../lib/routes";
import { Preparation } from "../preparation/Preparation";
import { ModelPolicy } from "./ModelPolicy";
import { ProjectContext } from "./ProjectContext";
import { useMessages } from "../../i18n";

export function Settings({
  project,
  index,
  operation,
  readOnly,
  workspace,
  onGo,
  onArchiveProject,
  onLaunch,
}: {
  project: Project;
  index: number;
  operation?: Operation;
  readOnly: boolean;
  workspace: { name: string; context: string[] };
  onGo: (r: Route) => void;
  onArchiveProject: () => void;
  onLaunch: (s: ActionRequest) => Promise<unknown>;
}) {
  const m = useMessages().project;
  const editable =!readOnly && !operation && !project.error;
  const [tab, setTab] = useState<"preparation" | "models" | "context" | "project">("preparation");
  const tabs = [["preparation", m.tabPreparation], ["models", m.tabModels], ["context", m.tabContext], ["project", m.tabProject]] as const;

  return (
    <div className="home settings" style={projectStyle(index)}>
      <div className="home-col">
        <p className="sub crumb">
          <button type="button" onClick={() => onGo({ route: "project", project: project.id })}>← {project.name}</button>
        </p>
        <h1>{m.settings}</h1>
        {operation ? <p className="sub">{m.busy(project.name)}</p> : null}
        {readOnly ? <p className="sub">{m.readOnlyNotice}</p> : null}

        <div className="job-tabs" role="tablist" aria-label={m.tabsAria}>
          {tabs.map(([t, label]) => (
            <button key={t} type="button" role="tab" aria-selected={tab === t} onClick={() => setTab(t)}>{label}</button>
          ))}
        </div>

        {tab === "preparation" ? <Preparation key={project.id} project={project} operation={operation} readOnly={readOnly} onLaunch={onLaunch} /> : null}

        {tab === "models" ? <ModelPolicy key={`policy-${project.id}`} project={project} editable={editable} /> : null}

        {tab === "context" ? <ProjectContext key={`context-${project.id}`} project={project} workspace={workspace} editable={editable} /> : null}

        {tab === "project" && editable ? (
          <section>
            <h2>{m.archive}</h2>
            <div className="setting-row">
              <span>{m.archiveHint}</span>
              <button
                type="button"
                className="button broken"
                onClick={() => {
                  if (window.confirm(m.confirmArchive(project.name))) onArchiveProject();
                }}
              >
                {m.archiveProject}
              </button>
            </div>
          </section>
        ) : null}
        {tab === "project" && !editable ? <p className="grey">{m.projectReadOnly}</p> : null}
      </div>
    </div>
  );
}
