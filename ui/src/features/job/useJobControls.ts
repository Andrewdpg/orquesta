import { useEffect, useState } from "react";
import type { JobAction, Operation, OperationControl, Project, Row } from "../../api";
import { errorText } from "../../lib/format";
import { useMessages } from "../../i18n";

/// What the person does to the job as a whole: its module, pausing or stopping its run, reopening it, archiving it.
/// The header and the Details tab offer the same reopen and archive, so they are built once here.
export function useJobControls({
  project,
  job,
  operation,
  onAction,
  onModule,
  onArchive,
  onControlOperation,
}: {
  project: Project;
  job: Row;
  operation?: Operation;
  onAction: (s: JobAction) => Promise<boolean>;
  onModule: (module: string | null) => Promise<void>;
  onArchive: () => Promise<void>;
  onControlOperation: (id: string, action: OperationControl) => void;
}) {
  const m = useMessages().job;
  const [module, setModule] = useState(job.module ?? "");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setModule(job.module ?? "");
  }, [job.module]);

  const commitModule = async (value: string) => {
    const previous = job.module ?? "";
    setModule(value);
    setError(null);
    try {
      await onModule(value.trim() || null);
    } catch (e) {
      setModule(previous);
      setError(errorText(e));
    }
  };

  return {
    module,
    setModule,
    commitModule,
    error,
    onPause: operation?.can_pause ? () => onControlOperation(operation.id, "pause") : undefined,
    onStop: operation?.can_stop
      ? () => {
          if (window.confirm(m.confirmStop)) onControlOperation(operation.id, "stop");
        }
      : undefined,
    /** Only for an approved or closed job. */
    onReopen:
      job.stage === "approved" || job.stage === "closed"
        ? () => {
            if (window.confirm(m.confirmReopen(job.job))) void onAction({ project: project.id, action: "reopen", job: job.job });
          }
        : undefined,
    onArchive: () => {
      if (!window.confirm(m.confirmArchive(job.job))) return;
      setError(null);
      void onArchive().catch((e) => setError(errorText(e)));
    },
  };
}
