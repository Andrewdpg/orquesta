import type { InitializedWorkspace, NewOpenedWorkspace } from "./generated";
import { apiFetch, getToken, readErrorDetail } from "./client";
import { msg } from "../i18n/index.ts";

async function post<T>(url: string, body: unknown, subject: string): Promise<T> {
  const answer = await apiFetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": getToken() },
    body: JSON.stringify(body),
  });
  if (!answer.ok) throw new Error(await readErrorDetail(answer, subject));
  return (await answer.json()) as T;
}

/** The workspace.yaml orquesta would write for the repos under `path`; with `create` it writes it. */
export const postWorkspaceInit = (path: string, name: string | undefined, create: boolean) =>
  post<InitializedWorkspace>(
    "/api/workspaces/init",
    { path, create, ...(name?.trim() ? { name: name.trim() } : {}) },
    msg().api.subject.workspaceInit,
  );

/** Opens a folder that already has a workspace.yaml. */
export const postWorkspaceOpen = (path: string) =>
  post<NewOpenedWorkspace>("/api/workspaces", { path }, msg().api.subject.workspaceOpen);
