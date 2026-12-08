import { useMemo } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import type { Stage, Operation, Project, Row } from "../../api";
import { fetchJob } from "../../api";
import { visibleFiles, type VisibleFile } from "./artifacts";
import { choosePending, pendingOfJob } from "../decisions/pending";
import { isRunning } from "./points";
import { blocksDecision, waitsForDecision, isToInvestigate } from "../decisions/questions";
import { graphOf } from "../plan/graph";

export function useJobDetail({
  project,
  job,
  operation,
  selectedPendingKey,
}: {
  project: Project;
  job: Row;
  operation?: Operation;
  selectedPendingKey: string | null;
}) {
  const detail = useQuery({
    queryKey: ["job", project.id, job.job, "session"],
    queryFn: () => fetchJob(project.id, job.job, true),
    placeholderData: keepPreviousData,
    refetchInterval: 5000,
  });

  const d = detail.data;
  const lock = d?.row.lock ?? job.lock;
  const running = isRunning(job.stage as Stage, Boolean(operation), d?.activity ?? null, lock);
  const jobGraph: Row = running ? job : { ...job, in_progress: null };
  const activity = running ? (d?.activity ?? null) : null;
  const steps = d?.combination?.steps ?? [];
  const map = d?.map ?? null;
  const runs = d?.runs ?? [];
  const files = useMemo<VisibleFile[]>(
    () => [...(d?.artifacts ?? []).map((a) => ({ ...a, area: false })), ...(d?.artifacts_area ?? []).map((a) => ({ ...a, area: true }))],
    [d],
  );
  const g = graphOf(jobGraph, steps, map, runs, d?.graph ?? null, d?.dag_state ?? null, activity, d?.growths ?? []);
  const jobPending = pendingOfJob(project, job.job).filter((p) => p.action !== "decide");
  const pending = choosePending(jobPending, selectedPendingKey);
  const decisions = d?.decisions ?? [];
  const isInvestigating = useMemo(() => new Set(d?.in_discovery ?? []), [d?.in_discovery]);
  const waitingOnes = decisions.filter((x) => waitsForDecision(x, isInvestigating));
  const blocking = waitingOnes.filter((x) => blocksDecision(x, isInvestigating));
  const inProgress = decisions.filter((x) => isToInvestigate(x, isInvestigating));
  const decided = decisions.filter((x) => x.mark !== "open");
  const visible = visibleFiles(files).length;

  return {
    detail,
    d,
    lock,
    running,
    jobGraph,
    activity,
    steps,
    map,
    runs,
    files,
    g,
    jobPending,
    pending,
    decisions,
    isInvestigating,
    waitingOnes,
    blocking,
    inProgress,
    decided,
    visible,
  };
}
