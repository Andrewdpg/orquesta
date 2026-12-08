import type { ConnectProvider, DockerStatus, Provider, ProviderTest } from "./generated";
import { apiFetch, readErrorDetail } from "./client";
import { msg } from "../i18n/index.ts";

const base = (harness: string) => `/api/providers/${encodeURIComponent(harness)}`;

async function json<T>(answer: Response, prefix: string): Promise<T> {
  if (!answer.ok) throw new Error(await readErrorDetail(answer, prefix));
  return (await answer.json()) as T;
}

function post(url: string, payload?: unknown): Promise<Response> {
  return apiFetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload ?? {}),
  });
}

export async function fetchProviders(): Promise<Provider[]> {
  return json(await apiFetch("/api/providers", { cache: "no-store" }), msg().api.subject.providers);
}

export async function connectProvider(harness: string, request: ConnectProvider = {}): Promise<Provider> {
  return json(await post(`${base(harness)}/connect`, request), msg().api.subject.connect);
}

export async function sendCode(harness: string, code: string): Promise<Provider> {
  return json(await post(`${base(harness)}/code`, { code }), msg().api.subject.code);
}

export async function disconnectProvider(harness: string): Promise<Provider> {
  return json(await post(`${base(harness)}/disconnect`), msg().api.subject.disconnect);
}

export async function testProvider(harness: string): Promise<ProviderTest> {
  return json(await post(`${base(harness)}/test`), msg().api.subject.test);
}

/// Whether Docker is ready and how the base image build is going. Reading starts nothing.
export async function fetchDocker(): Promise<DockerStatus> {
  return json(await apiFetch("/api/docker", { cache: "no-store" }), msg().api.subject.docker);
}

/// Starts building the base image (a build already running is left alone).
export async function buildDockerImage(): Promise<DockerStatus> {
  return json(await post("/api/docker/build"), msg().api.subject.docker);
}
