import type { ArtifactContent, FileDiff, ProviderModels, Trace } from "./generated";
import { apiFetch, readErrorDetail } from "./client";
import { msg } from "../i18n/index.ts";

export async function fetchModels(harness: "claude" | "opencode" | "agy"): Promise<ProviderModels> {
  const answer = await apiFetch(`/api/models?harness=${encodeURIComponent(harness)}`, { cache: "no-store" });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.modelCatalog));
  }
  return (await answer.json()) as ProviderModels;
}

export async function fetchArtifact(
  project: string,
  job: string,
  path: string,
  area: boolean,
): Promise<ArtifactContent> {
  const q = `path=${encodeURIComponent(path)}&area=${area ? 1 : 0}`;
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}/artifact?${q}`,
    { cache: "no-store" },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.file));
  }
  return (await answer.json()) as ArtifactContent;
}

export async function fetchTrace(project: string, job: string, name: string): Promise<Trace> {
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}/subagent/${encodeURIComponent(name)}`,
    { cache: "no-store" },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.trace));
  }
  return (await answer.json()) as Trace;
}

/// The diff of one file over the job, or over one step, from the job's own record of what each step changed.
export async function fetchJobDiff(project: string, job: string, repo: string, file: string, step?: string): Promise<FileDiff> {
  const q = `repo=${encodeURIComponent(repo)}&file=${encodeURIComponent(file)}${step ? `&step=${encodeURIComponent(step)}` : ""}`;
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}/diff?${q}`,
    { cache: "no-store" },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.file));
  }
  return (await answer.json()) as FileDiff;
}
