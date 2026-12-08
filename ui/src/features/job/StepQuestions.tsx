import type { TreeNode } from "../plan/DagGraph";
import { Questions } from "../decisions/Questions";
import { nodeOfQuestion } from "../decisions/questions";
import { useMessages } from "../../i18n";
import { useJob } from "./JobContext";

/// The first questions still waiting that were born in this step, beside its panel; the rest are in the Questions tab.
export function StepQuestions({ node, onSeeAll }: { node: TreeNode; onSeeAll: () => void }) {
  const { project, job, steps, waitingOnes, isInvestigating, d, readOnly, busy, onAction } = useJob();
  const m = useMessages().job;
  const here = waitingOnes.filter((x) => nodeOfQuestion(x.step, steps) === node.index);
  if (!here.length) return null;
  return (
    <section className="questions-section side">
      <h3>{m.questionsOfStep} · {here.length}</h3>
      <Questions
        project={project.id}
        job={job.job}
        decisions={here.slice(0, 3)}
        investigating={isInvestigating}
        compact
        marks={d?.marks ?? null}
        readOnly={readOnly}
        busy={busy}
        onAction={onAction}
      />
      <button type="button" className="link" onClick={onSeeAll}>{m.seeAllQuestions(here.length)}</button>
    </section>
  );
}
