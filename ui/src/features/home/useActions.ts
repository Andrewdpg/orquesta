import { errorText } from "../../lib/format";
import { useEffect, useRef, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  asksSharedTree,
  postAction,
  postControl,
  type ActionRequest,
  type JobAction,
  type OperationControl,
  type Workspace,
} from "../../api";
import { msg } from "../../i18n/index.ts";

export function useActions(
  workspaceData?: Workspace,
  onOpenProject?: (id: string) => void,
) {
  const queryClient = useQueryClient();
  const [notice, setNotice] = useState<string | null>(null);
  const [followedOperation, setFollowedOperation] = useState<string | null>(null);
  const timer = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timer.current) window.clearTimeout(timer.current);
    };
  }, []);

  function notify(message: string, ms = 2600) {
    setNotice(message);
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setNotice(null), ms);
  }

  const mut = useMutation({
    // Another job holds the folder's tree: the person decides, nothing is blocked silently (A.5).
    mutationFn: async (s: JobAction) => {
      try {
        return await postAction(s);
      } catch (e) {
        if (!asksSharedTree(e) || !window.confirm(e.message)) throw e;
        return postAction(s, true);
      }
    },
    onSuccess: (r, variables) => {
      void queryClient.invalidateQueries({ queryKey: ["workspace"] });
      void queryClient.invalidateQueries({ queryKey: ["job"] });
      setFollowedOperation(r.operation);
      const m = msg().home;
      const wait =
        variables.action === "reject"
          ? m.recordingRejection
          : variables.action === "approve"
            ? m.recordingApproval
            : m.actionStarted;
      notify(wait);
    },
  });

  const control = useMutation({
    mutationFn: ({ id, action, reason }: { id: string; action: OperationControl; reason?: string }) =>
      postControl(id, action, reason),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ["workspace"] });
      notify(msg().home.controlSent);
    },
  });

  useEffect(() => {
    if (!followedOperation || !workspaceData) return;
    const op = workspaceData.operations.find((o) => o.id === followedOperation);
    if (!op || op.state === "running") return;
    setFollowedOperation(null);
    if (op.state === "error") {
      notify(msg().home.failed(op.message), 7000);
    } else {
      notify(op.message, 4000);
    }
  }, [workspaceData, followedOperation]);

  function action(s: JobAction): Promise<boolean> {
    return mut.mutateAsync(s).then(
      () => true,
      (e) => {
        notify(errorText(e));
        return false;
      },
    );
  }

  async function launch(s: ActionRequest) {
    return mut.mutateAsync(s);
  }

  async function launchAndOpen(s: ActionRequest) {
    await mut.mutateAsync(s);
    if (onOpenProject) {
      onOpenProject(s.project);
    }
  }

  function controlOperation(id: string, operationAction: OperationControl, reason?: string) {
    void control
      .mutateAsync({ id, action: operationAction, reason })
      .catch((e) => notify(errorText(e)));
  }

  return {
    notice,
    notify,
    action,
    launch,
    launchAndOpen,
    controlOperation,
    busy: mut.isPending,
  };
}
