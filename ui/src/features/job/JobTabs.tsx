import { useRef } from "react";
import { useMessages } from "../../i18n";
import { useIndicator } from "../../ui/useIndicator";

export type JobTab = "flow" | "activity" | "changes" | "files" | "questions" | "details";

const ORDER: JobTab[] = ["flow", "activity", "changes", "files", "questions", "details"];

/// The six sections of a job. A number beside a tab is what still waits there; a tab with nothing pending has none.
export function JobTabs({ tab, counts, onTab }: { tab: JobTab; counts: Partial<Record<JobTab, number>>; onTab: (t: JobTab) => void }) {
  const m = useMessages().job;
  const labels: Record<JobTab, string> = {
    flow: m.tabFlow,
    activity: m.tabActivity,
    changes: m.tabChanges,
    files: m.tabFiles,
    questions: m.tabQuestions,
    details: m.tabDetails,
  };
  const box = useRef<HTMLDivElement>(null);
  useIndicator(box, '[aria-selected="true"]', tab);
  return (
    <div ref={box} className="job-tabs slider" role="tablist" aria-label={m.tabsAria}>
      {ORDER.map((t) => (
        <button key={t} type="button" role="tab" id={`job-tab-${t}`} aria-selected={tab === t} aria-controls="job-tabpanel" onClick={() => onTab(t)}>
          {labels[t]}
          {counts[t] ? <span className="job-tab-count">{counts[t]}</span> : null}
        </button>
      ))}
    </div>
  );
}
