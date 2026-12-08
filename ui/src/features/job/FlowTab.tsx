import type { Row } from "../../api";
import { Canvas } from "../plan/DagGraph";
import type { Map } from "../../api";
import { questionsByNode } from "../decisions/questions";
import { useMessages } from "../../i18n";
import { JobSummary, authorFiles } from "./JobSummary";
import { JobTotals } from "./JobTotals";
import { StepPanel } from "./StepPanel";
import { StepQuestions } from "./StepQuestions";
import { useJob } from "./JobContext";
import type { useJobDetail } from "./useJobDetail";

/// The graph of the job and, beside it, the job's summary or the panel of the step picked.
export function FlowTab({
  g,
  jobGraph,
  map,
  totals,
  selection,
  session,
  onSelect,
  onSession,
  onDismiss,
  onSeeQuestions,
}: {
  g: ReturnType<typeof useJobDetail>["g"];
  /** The job as the graph shows it: without the step in progress when nothing is running. */
  jobGraph: Row;
  map: Map | null;
  totals: { label: string; value: string; note?: string }[];
  selection: number | null | undefined;
  session: string | null;
  onSelect: (i: number) => void;
  onSession: (s: string | null) => void;
  onDismiss: () => void;
  onSeeQuestions: (step: number) => void;
}) {
  const m = useMessages().job;
  const { project, d, steps, runs, files, decisions, isInvestigating, scope, openFile, showTab, openScope } = useJob();
  const node = selection != null ? (g.nodes[selection] ?? null) : null;
  return (
    <>
      <div className="flow-row">
        {d ? (
          <Canvas
            nodes={g.nodes}
            waves={g.waves}
            dependencies={g.dependencies}
            selected={selection ?? null}
            onSelect={onSelect}
            questions={questionsByNode(decisions, steps, isInvestigating)}
          />
        ) : (
          <div className="canvas"><p className="grey canvas-loading">{m.readingPlan}</p></div>
        )}
        {!node && d ? <JobSummary files={authorFiles(d.runs, d.changes)} checks={d.checks} /> : null}
        {node ? (
          <StepPanel
            key={node.index}
            projectId={project.id}
            job={jobGraph}
            steps={steps}
            map={map}
            mapEdit={d?.map_edit ?? "no"}
            mapConfirm={d?.map_confirm ?? []}
            mapDigest={d?.map_digest ?? ""}
            findings={d?.findings ?? []}
            parallel={d?.parallel ?? null}
            runs={runs}
            files={files}
            changes={d?.changes ?? []}
            node={node}
            total={g.nodes.length}
            session={session}
            onSession={onSession}
            onViewFile={openFile}
            onActivity={() => showTab("activity")}
            onDismiss={onDismiss}
            scope={scope}
            onOpenScope={() => openScope()}
            extra={<StepQuestions node={node} onSeeAll={() => onSeeQuestions(node.index)} />}
          />
        ) : null}
      </div>
      {d ? <JobTotals items={totals} /> : null}
    </>
  );
}
