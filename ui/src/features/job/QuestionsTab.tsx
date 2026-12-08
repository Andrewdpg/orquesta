import { useState } from "react";
import type { Decision } from "../../api";
import { useJob } from "./JobContext";
import { Questions } from "../decisions/Questions";
import { QuestionCard } from "../decisions/QuestionCard";
import { useMessages } from "../../i18n";
import { howLongAgo } from "../home/order";

/// The open questions in three groups by level, then, hidden, the decided ones. Only what waits takes the view.
export function QuestionsTab({
  stepFilter = null,
  onClearFilter,
}: {
  /** Shows only the questions born in one step; the chip says which and clears it. */
  stepFilter?: { label: string; ids: ReadonlySet<string> } | null;
  onClearFilter?: () => void;
}) {
  const screen = useJob();
  const { project, job, inProgress, isInvestigating, d: detail, readOnly, busy, onAction } = screen;
  const marks = detail?.marks ?? null;
  const m = useMessages().job;
  const inStep = <T extends { id: string }>(xs: T[]) => (stepFilter ? xs.filter((x) => stepFilter.ids.has(x.id)) : xs);
  const waitingOnes = inStep(screen.waitingOnes);
  const decided = inStep(screen.decided);
  const [showResolved, setShowResolved] = useState(false);
  const groups = [
    { title: m.blockingTitle, ready: waitingOnes.filter((x) => x.level === "short"), card: true },
    { title: m.groupStops, ready: waitingOnes.filter((x) => x.level === "partial"), card: true },
    { title: m.openTitle, ready: waitingOnes.filter((x) => x.level === "free"), card: false },
  ];
  const last = decided.filter((x) => x.decision).sort((a, b) => b.unix - a.unix)[0];
  const list = (items: Decision[]) => (
    <Questions
      project={project.id}
      job={job.job}
      decisions={items}
      investigating={isInvestigating}
      marks={marks}
      readOnly={readOnly}
      busy={busy}
      onAction={onAction}
    />
  );
  return (
    <div className="tab-body tab-split panes">
      <div className="tab-main">
        {stepFilter ? (
          <div className="filter-chip">
            <span>{m.onlyStep(stepFilter.label)}</span>
            <button type="button" className="link" onClick={onClearFilter}>{m.showAll}</button>
          </div>
        ) : null}
        {inProgress.length ? <p className="meta">{m.investigating(inProgress.map((x) => x.id).join(", "))}</p> : null}
        {waitingOnes.length ? null : <p className="grey">{m.questionsNothing}</p>}
        {groups.map((g) =>
          g.ready.length ? (
            <section key={g.title} className="questions-section" aria-label={g.title}>
              <h3 className="meta">{g.title} · {g.ready.length}</h3>
              {g.card ? (
                <div className="question-cards">
                  {g.ready.map((d) => (
                    <QuestionCard key={d.id} project={project.id} job={job.job} d={d} investigating={isInvestigating} readOnly={readOnly} busy={busy} onAction={onAction} />
                  ))}
                </div>
              ) : (
                list(g.ready)
              )}
            </section>
          ) : null,
        )}
        {decided.length ? (
          <div className="resolved">
            <button type="button" className="link" aria-expanded={showResolved} onClick={() => setShowResolved(!showResolved)}>
              {showResolved ? m.hideResolved : m.showResolved(m.decidedQuestions(decided.length))}
            </button>
            {showResolved ? (
              <section className="questions-section" aria-label={m.decidedTitle}>
                <h3 className="meta">{m.decidedTitle}</h3>
                {list(decided)}
              </section>
            ) : null}
          </div>
        ) : null}
      </div>
      <aside className="tab-side" aria-label={m.levelsTitle}>
        <div className="card">
          <h3 className="k">{m.levelsTitle}</h3>
          <p><b>{m.levelBlocks}</b> <span className="grey">{m.levelBlocksText}</span></p>
          <p><b>{m.levelStops}</b> <span className="grey">{m.levelStopsText}</span></p>
          <p><b>{m.levelFree}</b> <span className="grey">{m.levelFreeText}</span></p>
        </div>
        {last ? (
          <div className="card" aria-label={m.lastDecidedTitle}>
            <h3 className="k">{m.lastDecidedTitle}</h3>
            <p>
              <span className="chip">{last.id}</span> {last.question}
            </p>
            <p>
              <b>{last.decision}</b>
              <span className="grey"> · {last.why ? `${last.why} · ` : ""}{howLongAgo(last.unix, Math.floor(Date.now() / 1000))}</span>
            </p>
          </div>
        ) : null}
      </aside>
    </div>
  );
}
