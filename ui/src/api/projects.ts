import type {
  ModelPolicy,
  ModelPolicyBody,
  ProjectFiles,
  ServerDirs,
  ProjectCreated,
  WorktreeCreated,
  Workspace,
  Ok,
  OutsideLink,
  CreateChain,
  ChainCreated,
  IntentView,
  SaveTemplate,
  TemplateKind,
  TemplateSaved,
  AskQuestion,
  Asked,
} from "./generated";
import { getToken, apiFetch, readErrorDetail, workspaceActual } from "./client";
import { msg } from "../i18n/index.ts";

export async function fetchWorkspace(): Promise<Workspace> {
  const wid = await workspaceActual();
  const answer = await apiFetch(`/api/workspaces/${encodeURIComponent(wid)}`, { cache: "no-store" });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.ui));
  }
  return (await answer.json()) as Workspace;
}

export async function postProject(name: string, path?: string): Promise<ProjectCreated> {
  const token = getToken();
  const wid = await workspaceActual();
  const answer = await apiFetch(`/api/workspaces/${encodeURIComponent(wid)}/projects`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify({ name, ...(path?.trim() ? { path: path.trim() } : {}) }),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.projectCreate));
  }
  return (await answer.json()) as ProjectCreated;
}

/** A git worktree of `project` on `branch` (created from `base` if new), as a project of its own. */
export async function postWorktree(project: string, branch: string, base?: string): Promise<WorktreeCreated> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/worktrees`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify({ branch: branch.trim(), ...(base?.trim() ? { base: base.trim() } : {}) }),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.worktreeCreate));
  }
  return (await answer.json()) as WorktreeCreated;
}

/// The jobs of a journey template for a task, in the project or in a new worktree of it. Launches nothing.
export async function postChain(project: string, body: CreateChain): Promise<ChainCreated> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/chains`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify(body),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.chainCreate));
  }
  return (await answer.json()) as ChainCreated;
}

/// Replaces the project's read-only context (the whole list); returns it as it was stored.
export async function postProjectContext(project: string, paths: string[]): Promise<string[]> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/context`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify({ paths }),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.projectContext));
  }
  return ((await answer.json()) as { paths: string[] }).paths;
}

export async function fetchProjectPolicy(project: string): Promise<ModelPolicy> {
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/policy`);
  if (!answer.ok) throw new Error(await readErrorDetail(answer, msg().api.subject.projectPolicy));
  return (await answer.json()) as ModelPolicy;
}

/// Replaces the `models` section of the project's policy; returns the policy as it reads back.
export async function postProjectPolicy(project: string, body: ModelPolicyBody): Promise<ModelPolicy> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/policy`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify(body),
  });
  if (!answer.ok) throw new Error(await readErrorDetail(answer, msg().api.subject.projectPolicy));
  return (await answer.json()) as ModelPolicy;
}

export async function postArchiveProject(project: string): Promise<Ok> {
  const token = getToken();
  const wid = await workspaceActual();
  const path = `/api/workspaces/${encodeURIComponent(wid)}/projects/${encodeURIComponent(project)}/archive`;
  const answer = await apiFetch(path, {
    method: "POST",
    headers: { "X-Orquesta-Action": token },
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.projectArchive));
  }
  return (await answer.json()) as Ok;
}

export async function fetchProjectFiles(project: string): Promise<ProjectFiles> {
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/files`, { cache: "no-store" });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.fileList));
  }
  return (await answer.json()) as ProjectFiles;
}

export async function fetchFolders(path?: string): Promise<ServerDirs> {
  const q = path ? `?path=${encodeURIComponent(path)}` : "";
  const answer = await apiFetch(`/api/dirs${q}`, { cache: "no-store" });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.folderPicker));
  }
  return (await answer.json()) as ServerDirs;
}

/** The project's symlinks that point outside it (they dangle inside the containers). */
export async function fetchOutsideLinks(project: string): Promise<OutsideLink[]> {
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/links`, { cache: "no-store" });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.links));
  }
  return (await answer.json()) as OutsideLink[];
}

/** `allow`: runs that do not write the link may read its target (read-only). `replace`: deletes the
 * link itself (never its target) and leaves a real folder. */
export async function postLinkAction(project: string, action: "allow" | "replace", link: string): Promise<Ok> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/links/${action}`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify({ link }),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.links));
  }
  return (await answer.json()) as Ok;
}

/// The intents of a project (built-in and its own): the chips of the home page, valid or with their reason.
export async function fetchIntents(project: string): Promise<IntentView[]> {
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/intents`, { cache: "no-store" });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.intentList));
  }
  return (await answer.json()) as IntentView[];
}

/// Deletes an own template (the built-in one it replaced comes back); the engine refuses an intent that
/// an own journey uses, and the error carries the reason.
export async function deleteTemplate(project: string, kind: TemplateKind, name: string): Promise<TemplateSaved> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/templates/delete`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify({ kind, name }),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.templateDelete));
  }
  return (await answer.json()) as TemplateSaved;
}

/// Saves an own template (an intent or a journey) from what the editor holds as plain data: the engine
/// writes the file and checks it; if it refuses, the error carries its reason and nothing was written.
export async function postTemplate(project: string, body: SaveTemplate): Promise<TemplateSaved> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/templates`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify(body),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.templateSave));
  }
  return (await answer.json()) as TemplateSaved;
}

/// One question about the project, answered by a read-only agent. It blocks until the answer is ready (seconds);
/// nothing is stored, neither here nor in the engine.
export async function postAsk(project: string, body: AskQuestion, signal?: AbortSignal): Promise<Asked> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/ask`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify(body),
    signal,
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.ask));
  }
  return (await answer.json()) as Asked;
}
