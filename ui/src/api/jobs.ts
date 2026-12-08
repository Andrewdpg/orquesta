import type {
  Activity,
  ActivityView,
  CreatePlan,
  RowView,
  Ok,
  Pending,
  PendingView,
  PlanCreated,
  Row,
  JobDetail,
  Map,
  MapEdited,
} from "./generated";
import { getToken, apiFetch, readErrorDetail } from "./client";
import { msg } from "../i18n/index.ts";

// ErrorItem represents the failed branch of the workspace views ({ proyecto, error }).
// It does not exist as a named struct in Rust because serde serializes it as an anonymous object in FilaVista, PendienteVista and ActividadVista.
export interface ErrorItem {
  project: string;
  error: string;
}

export function isJob(x: RowView): x is Row {
  return "stage" in x;
}

export function isPendingItem(x: PendingView): x is Pending {
  return "action" in x;
}

export function isActivity(x: ActivityView): x is Activity {
  return "step" in x;
}

export async function fetchJob(project: string, job: string, everything = false): Promise<JobDetail> {
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}${everything ? "?all=1" : ""}`,
    { cache: "no-store" },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.ui));
  }
  return (await answer.json()) as JobDetail;
}

export async function postArchivar(project: string, job: string): Promise<Ok> {
  const token = getToken();
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}/archive`,
    {
      method: "POST",
      headers: { "X-Orquesta-Action": token },
    },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.jobArchive));
  }
  return (await answer.json()) as Ok;
}

export async function postEditarPlan(project: string, job: string, combination: string): Promise<Ok> {
  const token = getToken();
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}/plan`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
      body: JSON.stringify({ combination }),
    },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.planEdit));
  }
  return (await answer.json()) as Ok;
}

export async function postMap(project: string, job: string, map: Map, expected: string, confirmModels = false): Promise<MapEdited> {
  const token = getToken();
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}/map`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
      body: JSON.stringify({ map, confirm_models: confirmModels, expected }),
    },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.mapEdit));
  }
  return (await answer.json()) as MapEdited;
}

export async function postModulo(project: string, job: string, module: string | null): Promise<Ok> {
  const token = getToken();
  const answer = await apiFetch(
    `/api/projects/${encodeURIComponent(project)}/jobs/${encodeURIComponent(job)}/module`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
      body: JSON.stringify({ module }),
    },
  );
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.module));
  }
  return (await answer.json()) as Ok;
}

export async function postPlan(project: string, plan: CreatePlan): Promise<PlanCreated> {
  const token = getToken();
  const answer = await apiFetch(`/api/projects/${encodeURIComponent(project)}/plans`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify(plan),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.planCreate));
  }
  return (await answer.json()) as PlanCreated;
}
