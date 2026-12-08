import type { Pending } from "../../api";
import { pendingPhrase } from "../job/voice";

/// One card of «Esperando por ti»: what is needed, and in which project and job.
export function QueueRow({
  pending,
  projectName,
  onOpen,
}: {
  pending: Pending;
  projectName: string;
  onOpen: () => void;
}) {
  const { phrase, verb, broken } = pendingPhrase(pending);
  return (
    <button type="button" className={`wait-card${broken ? " broken" : ""}`} onClick={onOpen}>
      <span className="wait-title">{phrase}</span>
      <span className="wait-sub">{projectName} · {pending.job}</span>
      <small>{verb}</small>
    </button>
  );
}
