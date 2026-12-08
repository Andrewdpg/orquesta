import { errorText } from "../../lib/format";
import { useQueryClient } from "@tanstack/react-query";
import { postArchiveProject, postProject, postWorktree } from "../../api";
import { msg } from "../../i18n/index.ts";

export function useProjectActions(notify: (msg: string, ms?: number) => void) {
  const queryClient = useQueryClient();

  async function archiveProject(projectId: string, onDone?: () => void) {
    try {
      await postArchiveProject(projectId);
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
      notify(msg().project.projectArchived);
      if (onDone) onDone();
    } catch (e) {
      notify(errorText(e), 6000);
    }
  }

  async function createProject(name: string, path?: string) {
    const r = await postProject(name, path);
    await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    notify(msg().project.projectCreated(r.id));
    return r.id;
  }

  /** Creates the worktree and returns its project's id; the caller shows the error. */
  async function createWorktree(project: string, branch: string, base?: string) {
    const r = await postWorktree(project, branch, base);
    await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    notify(msg().project.worktreeCreated(r.root));
    return r.id;
  }

  return { archiveProject, createProject, createWorktree };
}
