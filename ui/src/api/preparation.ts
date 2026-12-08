import type { State, Save, Ok } from "./generated";
import { getToken, apiFetch, readErrorDetail } from "./client";
import { msg } from "../i18n/index.ts";

export async function preparation(project: string): Promise<State> {
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/preparation`, {
    cache: "no-store",
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.preparation));
  }
  return (await answer.json()) as State;
}

export async function savePreparation(
  project: string,
  payload: Save,
): Promise<Ok> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/preparation`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify(payload),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.preparation));
  }
  return (await answer.json()) as Ok;
}

/** Accepts the on-disk version of the `Dockerfile` and `services.yaml` (the ones that came with the repo or
 * were edited by hand). Until accepted, orquesta does not build the image or start services. */
export async function acceptPreparation(project: string): Promise<Ok> {
  const token = getToken();
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/preparation/accept`,
    { method: "POST", headers: { "X-Orquesta-Action": token } },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.preparation));
  }
  return (await answer.json()) as Ok;
}
