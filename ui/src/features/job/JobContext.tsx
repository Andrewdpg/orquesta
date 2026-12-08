import { createContext, useContext } from "react";
import type { JobAction, Project, Row } from "../../api";
import type { Route } from "../../lib/routes";
import type { VisibleFile } from "./artifacts";
import type { JobTab } from "./JobTabs";
import type { ScopeFields } from "./scopeText";
import type { useJobDetail } from "./useJobDetail";

/// What every part of the job screen reads: which job, whether the person may act, the detail the server sent and
/// what the screen derived from it, and the few things a part asks the screen to do (open a file, a tab, the scope).
/// Parts take what is theirs alone as props and the rest from here.
export type JobScreen = ReturnType<typeof useJobDetail> & {
  project: Project;
  job: Row;
  readOnly: boolean;
  busy: boolean;
  scope: ScopeFields;
  onAction: (s: JobAction) => Promise<boolean>;
  onGo: (r: Route) => void;
  onContinue: (intent?: string) => void;
  openFile: (a: VisibleFile) => void;
  openScope: (prefill?: ScopeFields | null) => void;
  showTab: (t: JobTab) => void;
};

const Ctx = createContext<JobScreen | null>(null);
export const JobProvider = Ctx.Provider;

export function useJob(): JobScreen {
  const v = useContext(Ctx);
  if (!v) throw new Error("useJob outside the job screen");
  return v;
}
