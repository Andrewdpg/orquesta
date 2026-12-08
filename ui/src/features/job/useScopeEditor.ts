import { useState } from "react";
import type { JobAction, Project, Row } from "../../api";
import type { ScopePaths } from "./ScopeEditor";
import type { ScopeFields } from "./scopeText";

/// The scope panel in the header: opening it (from the chip or from the out-of-scope offer) and saving it.
export function useScopeEditor({ project, job, onAction }: { project: Project; job: Row; onAction: (s: JobAction) => Promise<boolean> }) {
  const [open, setOpen] = useState(false);
  // The paths the editor starts from when the out-of-scope offer opens it; null otherwise.
  const [prefill, setPrefill] = useState<ScopeFields | null>(null);
  const [session, setSession] = useState(0);

  // Opens the editor in the header and brings it into view; `prefill` is what the offer suggests.
  const openWith = (paths: ScopeFields | null) => {
    setPrefill(paths);
    setSession((n) => n + 1);
    setOpen(true);
    window.setTimeout(() => document.getElementById("job-scope")?.scrollIntoView({ behavior: "smooth", block: "start" }), 0);
  };

  const setOpenTo = (value: boolean) => {
    if (value) openWith(null);
    else {
      setOpen(false);
      setPrefill(null);
    }
  };

  return {
    open,
    prefill,
    session,
    openWith,
    setOpen: setOpenTo,
    // Plain save sends `scope`; with questions checked, `adopt-scope` also closes them as out of scope.
    save: async (paths: ScopePaths, questions: string[] | null) => {
      const base = { project: project.id, job: job.job, inside: paths.inside, outside: paths.outside, context: paths.context };
      const ok = await onAction(questions ? { ...base, action: "adopt-scope", questions } : { ...base, action: "scope" });
      if (ok) setOpenTo(false);
      return ok;
    },
  };
}
