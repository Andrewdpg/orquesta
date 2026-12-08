import type { OriginRef, Project } from "../../api";
import type { Route } from "../../lib/routes";
import { useMessages } from "../../i18n";
import { stageLabel } from "./voice";
import { component, neighbors, stateWord, tone, type Neighbor } from "./journey";

/// The direct neighbors of the job: what it comes from and what follows it. Every pill carries its state and
/// opens that job. It shows nothing for a job that is alone.
export function JourneyStrip({
  projects,
  here,
  blockedBy = [],
  onGo,
  onAdd,
}: {
  projects: Project[];
  here: OriginRef;
  /** The halted origins that keep this job from being approved. */
  blockedBy?: string[];
  onGo: (r: Route) => void;
  /** Starts another job from this one; absent when the page is read only. */
  onAdd?: () => void;
}) {
  const m = useMessages().job;
  const { from, follows } = neighbors(projects, here);
  if (!from.length && !follows.length) return null;

  const words = { approved: m.stateApproved, halted: m.stateHalted, running: m.stateRunning };
  const pill = (n: Neighbor) => (
    <button
      key={`${n.project}/${n.job}`}
      type="button"
      className="journey-pill"
      disabled={!n.row}
      title={n.row ? undefined : m.journeyMissing}
      onClick={() => onGo({ route: "job", project: n.project, job: n.job, plan: false })}
    >
      <span className={`journey-dot ${tone(n.row)}`} aria-hidden="true" />
      {n.job}
      {n.row ? <span className="journey-state">{n.row.stage === "approved" ? "✓ " : ""}{stateWord(n.row, words, stageLabel)}</span> : null}
    </button>
  );

  return (
    <nav className="journey-strip" aria-label={m.journey}>
      <span className="journey-label">{m.journeyFrom}</span>
      {from.length ? from.map(pill) : <span>{m.journeyStart}</span>}
      <span aria-hidden="true">→</span>
      <span className="journey-pill here" aria-current="true">{here.job}<span className="journey-state">{m.journeyThis}</span></span>
      {follows.length ? (
        <>
          <span aria-hidden="true">→</span>
          <span className="journey-label">{m.journeyFollows}</span>
          {follows.map(pill)}
        </>
      ) : null}
      {onAdd ? <button type="button" className="journey-pill add" onClick={onAdd}>{m.journeyOther}</button> : null}
      <button type="button" className="link-button journey-full" onClick={() => onGo({ route: "journey", project: here.project ?? "", job: here.job })}>
        {m.journeyFull(component(projects, here).length)} ↗
      </button>
      {blockedBy.length ? <span className="journey-blocked" role="status">{m.waitsOnOrigins(blockedBy.join(", "))}</span> : null}
    </nav>
  );
}
