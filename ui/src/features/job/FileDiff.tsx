import { useQuery } from "@tanstack/react-query";
import { fetchJobDiff } from "../../api";
import { useMessages } from "../../i18n";
import { parseDiff } from "./diff";

/// The diff of one file of the job (the whole job, or one step), read from the job's own record.
export function FileDiffView({ project, job, repo, file, step }: { project: string; job: string; repo: string; file: string; step?: string }) {
  const m = useMessages().job;
  const q = useQuery({ queryKey: ["diff", project, job, repo, file, step ?? ""], queryFn: () => fetchJobDiff(project, job, repo, file, step), staleTime: 60_000 });
  if (q.isPending) return <p className="grey">{m.diffLoading}</p>;
  if (q.isError) return <p className="panel-alert">{q.error.message}</p>;
  if (!q.data.available) return <p className="grey">{m.diffNone}</p>;
  const lines = parseDiff(q.data.diff);
  return (
    <div className="diff-view" aria-label={m.diffOf(file)}>
      {lines.length ? (
        <div className="diff-lines">
          {lines.map((l, i) => (
            <div key={i} className={`diff-row diff-${l.kind}`}>
              <span className="diff-n">{l.n ?? ""}</span>
              <span className="diff-t">{l.kind === "hunk" ? l.text : `${l.kind === "add" ? "+" : l.kind === "del" ? "\u2212" : " "} ${l.text}`}</span>
            </div>
          ))}
        </div>
      ) : (
        <p className="grey">{m.diffNoLines}</p>
      )}
      {q.data.truncated ? <p className="grey">{m.diffCut}</p> : null}
    </div>
  );
}
