import { Segmented } from "../../ui/Segmented";
import { useRef, useState } from "react";
import type { Project } from "../../api";
import { projectStyle } from "../../lib/color";
import { pendingOf } from "../decisions/pending";
import { projectOf } from "../project/project";
import { navTree } from "./tree";
import type { Route } from "../../lib/routes";
import { LOCALES, setLocale, useLocale, useMessages } from "../../i18n";
import { applyTheme, saveTheme, readTheme, type Theme } from "../../lib/theme";
import { useDismiss } from "../../ui/useDismiss";

const THEMES: Theme[] = ["light", "dark", "system"];
/// A language is named in its own language, in every language.
const LANGUAGE_NAMES = { en: "English", es: "Español" } as const;

function Account({ n }: { n: number }) {
  return n > 0 ? <small>{n}</small> : null;
}

export function NavBar({
  projects,
  hasReleases,
  path,
  onGo,
  readOnly,
  onNewProject,
  onOpenWorkspace,
}: {
  projects: Project[];
  hasReleases: boolean;
  path: Route;
  onGo: (r: Route) => void;
  readOnly: boolean;
  onNewProject: () => void;
  onOpenWorkspace: () => void;
}) {
  const m = useMessages().nav;
  const locale = useLocale();
  const [open, setOpen] = useState(false);
  const [themeName, setTheme] = useState<Theme>(readTheme);
  const [prefs, setPrefs] = useState(false);
  const prefsRef = useRef<HTMLDivElement>(null);
  const barRef = useRef<HTMLElement>(null);
  useDismiss(open, barRef, () => setOpen(false));
  useDismiss(prefs, prefsRef, () => setPrefs(false));
  const active = "project" in path ? path.project : null;
  // Templates belong to a project: the open one, or the first.
  const templatesProject = active ?? projects[0]?.id ?? null;
  const total = projects.reduce((n, p) => n + pendingOf(p.pending).length, 0);

  const go = (r: Route) => {
    setOpen(false);
    onGo(r);
  };
  const chooseTheme = (t: Theme) => {
    setTheme(t);
    saveTheme(t);
    applyTheme(t);
  };
  const on = (v: boolean) => (v ? "it on" : "it");

  return (
    <aside ref={barRef} className={`bar ${open ? "open" : ""}`}>
      <div className="bar-head">
        <div className="mark">
          <span className="notes" aria-hidden="true">
            <i />
          </span>
          orquesta
        </div>
        <button
          type="button"
          className="bar-menu"
          aria-expanded={open}
          aria-controls="bar-content"
          onClick={() => setOpen(!open)}
        >
          {m.menu}
        </button>
      </div>

      <nav id="bar-content" className="bar-body" aria-label={m.navigation}>
        <button type="button" className={on(path.route === "home")} onClick={() => go({ route: "home" })}>
          {m.home} <Account n={total} />
        </button>

        <div className="lbl lbl-row">
          {m.projects}
          {readOnly ? null : (
            <button type="button" className="lbl-add" title={m.newProject} aria-label={m.newProject} onClick={() => { setOpen(false); onNewProject(); }}>
              +
            </button>
          )}
        </div>
        {navTree(projects).map(({ project: p, index: i, sub }) => {
          const pending = pendingOf(p.pending);
          const jobs = projectOf(p.jobs);
          const own = active === p.id;
          return (
            <div key={p.id}>
              <button
                type="button"
                className={`${on(own && !("module" in path && path.module))}${sub ? " sub" : ""}`}
                style={projectStyle(i)}
                onClick={() => go({ route: "project", project: p.id })}
              >
                <span className="pt" />
                {p.name}
                {p.worktree ? (
                  <span className="branch" title={m.worktree(p.worktree.branch)}>
                    {p.worktree.branch ?? m.detached}
                  </span>
                ) : null}
                <Account n={pending.length} />
              </button>
              {own
                ? p.modules.map((m) => (
                    <button
                      key={m}
                      type="button"
                      className={`${on(path.route === "project" && path.module === m)} mod`}
                      onClick={() => go({ route: "project", project: p.id, module: m })}
                    >
                      {m}
                      <Account
                        n={
                          pending.filter((x) => {
                            const t = jobs.find((t) => t.job === x.job);
                            return t?.module === m;
                          }).length
                        }
                      />
                    </button>
                  ))
                : null}
            </div>
          );
        })}
        <div className="bar-foot">
          {templatesProject ? (
            <button type="button" className={on(path.route === "templates")} onClick={() => go({ route: "templates", project: templatesProject })}>
              {m.templates}
            </button>
          ) : null}
          {hasReleases ? (
            <button type="button" className={on(path.route === "releases")} onClick={() => go({ route: "releases" })}>
              {m.releases}
            </button>
          ) : null}
          <button type="button" className={on(path.route === "providers")} onClick={() => go({ route: "providers" })}>
            {m.providers}
          </button>
          <div className="prefs" ref={prefsRef}>
            {prefs ? (
              <div className="prefs-menu pop" role="dialog" aria-label={m.preferences}>
                {readOnly ? null : (
                  <button type="button" className="it" onClick={() => { setPrefs(false); setOpen(false); onOpenWorkspace(); }}>
                    {m.openWorkspace}
                  </button>
                )}
                <Segmented selected={themeName} className="themes" role="group" aria-label={m.theme}>
                  {THEMES.map((t) => (
                    <button key={t} type="button" aria-pressed={themeName === t} onClick={() => chooseTheme(t)}>
                      {m[t]}
                    </button>
                  ))}
                </Segmented>
                <Segmented selected={locale} className="themes" role="group" aria-label={m.language}>
                  {LOCALES.map((l) => (
                    <button key={l} type="button" lang={l} aria-pressed={locale === l} onClick={() => setLocale(l)}>
                      {LANGUAGE_NAMES[l]}
                    </button>
                  ))}
                </Segmented>
              </div>
            ) : null}
            <button type="button" className="it" aria-expanded={prefs} onClick={() => setPrefs(!prefs)}>
              {m.preferences}
            </button>
          </div>
        </div>
      </nav>
    </aside>
  );
}
