import { PlanComposer } from "./PlanComposer";
import type { PlanEditorState } from "./usePlanEditor";
import type { Project } from "../../api";
import { useMessages } from "../../i18n";

export function PlanEditorOverlay({
  editor,
  projects,
  readOnly,
  onDirtyChange,
  onDismiss,
  onGoProject,
  onSave,
}: {
  editor: PlanEditorState;
  projects: Project[];
  readOnly: boolean;
  onDirtyChange: (dirty: boolean) => void;
  onDismiss: () => void;
  onGoProject: () => void;
  onSave: (combination: string) => Promise<void>;
}) {
  const m = useMessages().plan;
  return (
    <PlanComposer
      project={editor.project}
      index={projects.findIndex((p) => p.id === editor.project.id)}
      planId={editor.planId}
      base={editor.base}
      model={editor.model}
      initialSteps={editor.initialSteps}
      mode={readOnly ? "read-only" : "new"}
      meta={`${m.manualPlan}${editor.module ? ` · ${editor.module}` : ""}`}
      back={{ text: m.cancel, onClick: onDismiss }}
      onDirtyChange={onDirtyChange}
      onGoProject={onGoProject}
      onSave={onSave}
    />
  );
}
