import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { postPlan, type CreatePlan, type CombinationStep, type Project } from "../../api";
import { msg } from "../../i18n/index.ts";

export type PlanEditorState = {
  project: Project;
  module: string | null;
  planId: string;
  base: string;
  model: string;
  initialSteps?: CombinationStep[] | null;
};

export function usePlanEditor(notify: (msg: string, ms?: number) => void) {
  const queryClient = useQueryClient();
  const [planEditor, setPlanEditorState] = useState<PlanEditorState | null>(null);
  const editorOpen = useRef(false);
  const editorDirty = useRef(false);
  const hashActual = useRef(window.location.hash);

  const setPlanEditor = (e: PlanEditorState | null) => {
    editorOpen.current = e != null;
    editorDirty.current = false;
    setPlanEditorState(e);
  };

  useEffect(() => {
    const onValueChange = () => {
      if (editorOpen.current) {
        if (editorDirty.current && !window.confirm(msg().plan.unsavedLeave)) {
          window.history.replaceState(null, "", hashActual.current);
          return;
        }
        setPlanEditor(null);
      }
      hashActual.current = window.location.hash;
    };
    window.addEventListener("hashchange", onValueChange);
    return () => window.removeEventListener("hashchange", onValueChange);
  }, []);

  async function createPlan(plan: CreatePlan & { project: string }) {
    const r = await postPlan(plan.project, {
      id: plan.id,
      combination: plan.combination,
      module: plan.module,
    });
    await queryClient.invalidateQueries({ queryKey: ["workspace"] });
    notify(msg().plan.planCreated(r.job));
    return r.job;
  }

  return {
    planEditor,
    setPlanEditor,
    editorDirty,
    createPlan,
  };
}
