import { useQuery } from "@tanstack/react-query";
import { fetchArtifact, type Row } from "../../api";
import { useMessages } from "../../i18n";
import { cost, duration, errorText } from "../../lib/format";
import { Markdown } from "../../ui/Markdown";

/// What a job that answers a question answered, and what getting it cost: shown above «What next?» once the job is
/// approved. The file is the one the job names as its answer; the cost and time are the job's.
export function AnswerCard({ project, job, path }: { project: string; job: Row; path: string }) {
  const m = useMessages().job;
  const answer = useQuery({
    queryKey: ["answer", project, job.job, path],
    queryFn: () => fetchArtifact(project, job.job, path, true),
    staleTime: 30_000,
  });
  return (
    <section className="answer-card" aria-label={m.answered}>
      <div className="intent-title">{m.answered}</div>
      {answer.isError ? <p className="notice-line">{errorText(answer.error)}</p> : null}
      {answer.data ? <Markdown text={answer.data.text} /> : null}
      <p className="grey">{m.answerCost(cost(job.cost_usd), duration(job.seconds))}</p>
    </section>
  );
}
