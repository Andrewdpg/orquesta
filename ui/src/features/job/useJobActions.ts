import { useQueryClient } from "@tanstack/react-query";
import { postArchivar, postEditarPlan, postModulo } from "../../api";
import { msg } from "../../i18n/index.ts";

export function useJobActions(notify: (msg: string, ms?: number) => void) {
  const queryClient = useQueryClient();

  async function archiveJob(projectId: string, jobId: string) {
    await postArchivar(projectId, jobId);
    await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    await queryClient.invalidateQueries({ queryKey: ["job"] });
    notify(msg().job.jobArchived);
  }

  async function changeModule(projectId: string, jobId: string, module: string | null) {
    await postModulo(projectId, jobId, module);
    await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    await queryClient.invalidateQueries({ queryKey: ["job"] });
    notify(module ? msg().job.moduleSet(module) : msg().job.noModule);
  }

  async function savePlanIn(projectId: string, jobId: string, combination: string) {
    await postEditarPlan(projectId, jobId, combination);
    await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    await queryClient.invalidateQueries({ queryKey: ["job"] });
    notify(msg().job.planSaved);
  }

  return { archiveJob, changeModule, savePlanIn };
}
