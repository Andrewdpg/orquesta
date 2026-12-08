import type { Provider } from "../../api";

/// What the first-run screen still needs: a connected provider and an open project. The third step, launching a job,
/// is the ordinary home, so the screen goes away once both are done. Without the providers read yet, only the
/// project decides, so a workspace that already has projects does not flash the screen.
export function setupState(providers: Provider[] | undefined, projects: number): { provider: boolean; folder: boolean; needed: boolean } {
  const folder = projects > 0;
  const provider = providers ? providers.some((p) => p.connected) : true;
  return { provider, folder, needed: !provider || !folder };
}
