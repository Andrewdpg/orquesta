import type { Provider } from "../../api";
import { NAMES } from "../providers/Providers";
import { DockerCard } from "../providers/DockerCard";
import { setupState } from "./firstRun";
import { useMessages } from "../../i18n";

/// The home of an installation that cannot launch anything yet: three steps, the first two with their button, and
/// the state of Docker below. It replaces the home until a provider is connected and a project is open.
export function FirstRun({
  providers,
  projects,
  readOnly,
  onGoProviders,
  onOpenWorkspace,
}: {
  providers: Provider[] | undefined;
  projects: number;
  readOnly: boolean;
  onGoProviders: () => void;
  onOpenWorkspace: () => void;
}) {
  const m = useMessages().home.firstRun;
  const { provider, folder } = setupState(providers, projects);
  const names = (providers ?? []).filter((p) => p.connected).map((p) => NAMES[p.harness] ?? p.harness).join(", ");
  // The step that waits for the person is the first one not done.
  const current = !provider ? 1 : !folder ? 2 : 3;
  const mark = (n: number, done: boolean) => (
    <div className="first-step-head">
      <span className={`first-badge${done ? " done" : n === current ? " now" : ""}`}>{done ? "✓" : n}</span>
      <span className="grey">{m.step(n)}</span>
    </div>
  );
  return (
    <div className="home first-run">
      <div className="home-col">
        <div className="first-head">
          <h1>{m.title}</h1>
          <p className="sub">{m.lead}</p>
        </div>
        <ol className="first-steps">
          <li className={current === 1 ? "now" : undefined}>
            {mark(1, provider)}
            <h2>{m.providerTitle}</h2>
            <p>{provider ? m.providerTextDone(names) : m.providerTextPending}</p>
            {provider ? <span className="first-done">{m.done}</span> : readOnly ? null : <button type="button" className="button primary" onClick={onGoProviders}>{m.providerAction}</button>}
          </li>
          <li className={current === 2 ? "now" : undefined}>
            {mark(2, folder)}
            <h2>{m.folderTitle}</h2>
            <p>{folder ? m.folderDone : m.folderText}</p>
            {folder ? <span className="first-done">{m.done}</span> : readOnly ? null : <button type="button" className="button primary" onClick={onOpenWorkspace}>{m.folderAction}</button>}
          </li>
          <li className="later">
            {mark(3, false)}
            <h2>{m.launchTitle}</h2>
            <p>{m.launchText}</p>
          </li>
        </ol>
        <DockerCard readOnly={readOnly} />
      </div>
    </div>
  );
}
