import { useState, type FormEvent } from "react";
import type { AddAction, JobAction, Project, Row } from "../../api";
import type { Route } from "../../lib/routes";

/// «Add step»: an action that needs nothing more runs at once; one that needs a request (or the person's word that
/// they saw the rejections) opens a form first, and runs when it is sent.
export function useAddStep({
  project,
  job,
  onAction,
  onGo,
}: {
  project: Project;
  job: Row;
  onAction: (s: JobAction) => Promise<boolean>;
  onGo: (r: Route) => void;
}) {
  const [pendingAction, setPendingAction] = useState<AddAction | null>(null);
  const [seenAdd, setSeenAdd] = useState(false);
  const [request, setRequest] = useState("");

  const run = (action: AddAction, seen: boolean) => {
    if (action === "agent") {
      return onAction({ project: project.id, action: "add-step", job: job.job, task: request.trim(), seen });
    }
    if (action === "edit") return Promise.resolve(false);
    return onAction({ project: project.id, action: action === "followup" ? "continue" : action, job: job.job, seen });
  };

  const cancel = () => {
    setPendingAction(null);
    setRequest("");
    setSeenAdd(false);
  };

  return {
    pendingAction,
    seenAdd,
    request,
    setSeenAdd,
    setRequest,
    cancel,
    add: (action: AddAction) => {
      if (action === "edit") {
        onGo({ route: "job", project: project.id, job: job.job, plan: true });
        return;
      }
      setRequest("");
      setSeenAdd(false);
      if (action === "agent" || job.rejections > 0) {
        setPendingAction(action);
      } else {
        setPendingAction(null);
        void run(action, false);
      }
    },
    ask: async (e: FormEvent) => {
      e.preventDefault();
      if (!pendingAction) return;
      if (pendingAction === "agent" && !request.trim()) return;
      if (await run(pendingAction, job.rejections > 0 ? seenAdd : false)) cancel();
    },
  };
}
