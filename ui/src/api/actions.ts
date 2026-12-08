import type { Action, Control, OperationCreated } from "./generated";
import { getToken, apiFetch, readErrorDetail } from "./client";
import { msg } from "../i18n/index.ts";

/// The code of the 409 the server answers when other jobs hold the folder's tree (A.5).
export const SHARED_TREE = "http.actions.shared_tree";

/// A rejected action, with the error's code when the server sent one.
export class ActionError extends Error {
  constructor(
    message: string,
    readonly code?: string,
  ) {
    super(message);
  }
}

/// Whether the rejection asks the person to confirm launching a writer over a shared tree.
export function asksSharedTree(e: unknown): e is ActionError {
  return e instanceof ActionError && e.code === SHARED_TREE;
}

/// Every action the UI sends through `POST /api/actions`.
export type JobAction = Action;

/// `confirm` is the person's answer to [`asksSharedTree`]: it travels beside the action, not inside it.
export async function postAction(requestData: Action, confirmSharedTree = false): Promise<OperationCreated> {
  const token = getToken();
  const body = confirmSharedTree ? { ...requestData, confirm_shared_tree: true } : requestData;
  const answer = await apiFetch("/api/actions", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify(body),
  });
  if (!answer.ok) {
    let code: string | undefined;
    let detail = msg().api.httpStatus(msg().api.subject.action, answer.status);
    try {
      const payload = (await answer.json()) as { error?: string; code?: string };
      if (payload.error) detail = payload.error;
      code = payload.code;
    } catch {
      // No JSON; the status remains.
    }
    throw new ActionError(detail, code);
  }
  return (await answer.json()) as OperationCreated;
}

export async function postControl(
  operation: string,
  action: Control,
  reason?: string,
): Promise<OperationCreated> {
  const token = getToken();
  const answer = await apiFetch(`/api/operations/${encodeURIComponent(operation)}/control`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Orquesta-Action": token },
    body: JSON.stringify({ action, ...(reason ? { reason } : {}) }),
  });
  if (!answer.ok) {
    throw new Error(await readErrorDetail(answer, msg().api.subject.control));
  }
  return (await answer.json()) as OperationCreated;
}
