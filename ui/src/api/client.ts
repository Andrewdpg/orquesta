import { plain } from "../lib/format.ts";
import type { Workspace, OpenedWorkspace } from "./generated";
import { currentLocale, msg } from "../i18n/index.ts";

const TOKEN_KEY = "orquesta-token";

function embeddedToken(): string | undefined {
  return (window as Window & { __ORQUESTA_ACTIONS__?: string }).__ORQUESTA_ACTIONS__;
}

/// In remote mode the page arrives without a token (empty, not absent): the person pastes it and it stays in the
/// browser session, which is cleared when the tab is closed.
export function isRemote(): boolean {
  return embeddedToken() === "";
}

export function savedToken(): string | null {
  try {
    return sessionStorage.getItem(TOKEN_KEY);
  } catch {
    return null;
  }
}

export function saveToken(token: string): void {
  try {
    sessionStorage.setItem(TOKEN_KEY, token);
  } catch {
    // Without session storage there is no way to remember it: it is requested again.
  }
}

export function getToken(): string {
  const token = embeddedToken() || savedToken();
  if (!token) throw new Error(msg().api.noToken);
  return token;
}

/// `fetch` with the page's or the session's token. A 401 in remote mode clears the saved token
/// and reloads, which asks for it again.
export async function apiFetch(url: string, init: RequestInit = {}): Promise<Response> {
  const token = embeddedToken() || savedToken();
  const headers = new Headers(init.headers);
  if (token && !headers.has("X-Orquesta-Action")) headers.set("X-Orquesta-Action", token);
  if (!headers.has("Accept-Language")) headers.set("Accept-Language", currentLocale());
  const answer = await fetch(url, { ...init, headers });
  if (answer.status === 401 && isRemote() && savedToken()) {
    try {
      sessionStorage.removeItem(TOKEN_KEY);
    } catch {
      // Nothing to clear.
    }
    window.location.reload();
  }
  return answer;
}

export async function readErrorDetail(answer: Response, prefix: string): Promise<string> {
  let detail = msg().api.httpStatus(prefix, answer.status);
  try {
    const payload = (await answer.json()) as { error?: string };
    if (payload.error) detail = plain(payload.error);
  } catch {
    // No JSON; the status remains.
  }
  return detail;
}

/// The server injects `window.__ORQUESTA_BOOT__` before the module. In `vite dev` it does not exist and the
/// app does a normal fetch.
export function bootData(): Workspace | undefined {
  const text = (window as Window & { __ORQUESTA_BOOT__?: string }).__ORQUESTA_BOOT__;
  if (!text) return undefined;
  try {
    const v = JSON.parse(text) as Workspace;
    return v && typeof v === "object" && "name" in v ? v : undefined;
  } catch {
    return undefined;
  }
}

/// The server can serve the UI in read-only mode: the page offers no actions and the POST is
/// rejected on the server side.
export function isReadOnly(): boolean {
  return (window as Window & { __ORQUESTA_READ_ONLY__?: boolean }).__ORQUESTA_READ_ONLY__ === true;
}

/// The workspace this page shows: the one from `?w=` (the `orquesta ui` link carries it), the one from
/// boot or, with neither (`vite dev`, remote mode), the first one open in the installation.
let workspace: string | undefined;

/// Nothing is open in this installation yet: the page offers to open or create one, it is not a failure.
export class NoWorkspaceError extends Error {}

export async function workspaceActual(): Promise<string> {
  workspace ??= new URLSearchParams(window.location.search).get("w") ?? bootData()?.id;
  if (workspace) return workspace;
  const answer = await apiFetch("/api/workspaces", { cache: "no-store" });
  if (!answer.ok) throw new Error(await readErrorDetail(answer, msg().api.subject.workspaceList));
  const openedWorkspaces = (await answer.json()) as OpenedWorkspace[];
  if (openedWorkspaces.length === 0) {
    throw new NoWorkspaceError(msg().api.noWorkspaces);
  }
  workspace = openedWorkspaces[0].id;
  return workspace;
}
