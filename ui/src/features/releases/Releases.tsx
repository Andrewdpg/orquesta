import type { Project, Release } from "../../api";
import { projectStyle } from "../../lib/color";
import { useMessages } from "../../i18n";

export function Releases({
  releases,
  projects,
  onProject,
}: {
  releases: Release[];
  projects: Project[];
  onProject: (id: string) => void;
}) {
  const m = useMessages().releases;
  return (
    <div className="home releases">
      <div className="home-col">
        <h1>{m.title}</h1>
        <p className="sub">{m.intro}</p>
        {releases.length ? null : <p className="grey">{m.empty}</p>}
        {releases.map((r) => (
          <section key={r.name}>
            <h2>{m.name(r.name)}</h2>
            <p className="sub">
              {m.projects(r.summary.projects)} · {m.jobs(r.summary.jobs)}
              {" · "}
              {r.checklist_complete ? m.checklistComplete : m.missing(r.summary.pending_gates)}
            </p>
            {r.projects.map((id) => {
              const i = projects.findIndex((p) => p.id === id);
              return (
                <button key={id} type="button" className="row" style={i >= 0 ? projectStyle(i) : undefined} onClick={() => onProject(id)}>
                  <span className="pt" aria-hidden="true" />
                  {i >= 0 ? projects[i].name : id}
                </button>
              );
            })}
            {r.gates.map((c) => (
              <div key={c.id} className={`row ${c.done ? "done" : ""}`}>
                <span aria-hidden="true">{c.done ? "✓" : "○"}</span>
                {c.name}
              </div>
            ))}
          </section>
        ))}
      </div>
    </div>
  );
}
