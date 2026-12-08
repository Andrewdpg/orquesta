import { errorText } from "../../lib/format";
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { buildDockerImage, fetchDocker } from "../../api";
import { useMessages } from "../../i18n";

/// Whether Docker is ready for the agents and, when the base image is missing, a button that builds it
/// with its progress. Nothing is built unless this button is pressed.
export function DockerCard({ readOnly }: { readOnly: boolean }) {
  const m = useMessages().providers.docker;
  const qc = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const q = useQuery({
    queryKey: ["docker"],
    queryFn: fetchDocker,
    // While it builds the progress is read every second; otherwise only when asked.
    refetchInterval: (query) => (query.state.data?.build.running ? 1000 : false),
  });
  const d = q.data;
  const start = async () => {
    setError(null);
    try {
      qc.setQueryData(["docker"], await buildDockerImage());
    } catch (e) {
      setError(errorText(e));
    }
  };
  const failed = d?.build.finished === false && !d.build.running;
  const text = !d
    ? ""
    : d.state === "not_installed" ? m.notInstalled
    : d.state === "not_running" ? m.notRunning
    : d.state === "building" ? m.building(d.build.step, d.build.steps)
    : d.state === "image_missing" ? (failed ? m.failed : m.imageMissing)
    : m.ready;
  return (
    <section className="docker-card" aria-label={m.title}>
      <h2>{m.title}</h2>
      {q.isError ? <p className="panel-alert">{q.error.message}</p> : <p className={d?.state === "ready" ? "" : "grey"}>{text}</p>}
      {error ? <p className="panel-alert">{error}</p> : null}
      {d && (d.state === "building" || failed) && d.build.tail.length ? <pre className="docker-tail">{d.build.tail.slice(-8).join("\n")}</pre> : null}
      <div className="docker-actions">
        {!readOnly && d?.state === "image_missing" ? <button type="button" className="button primary" onClick={() => void start()}>{failed ? m.retry : m.build}</button> : null}
        {d?.state !== "building" ? <button type="button" className="button" onClick={() => void q.refetch()}>{m.check}</button> : null}
      </div>
    </section>
  );
}
