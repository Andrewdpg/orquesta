import { useQuery } from "@tanstack/react-query";
import { fetchIntents, type Project } from "../../api";
import { useMessages } from "../../i18n";
import { labelOf, offeredAfter, usable } from "../chat/intents";
import { Hint } from "../../ui/Hint";
import { Menu } from "../../ui/Menu";

/// When a job is approved: start another from it, by intent, or prepare a whole journey from a template.
/// Starting another opens the home box with this job as its origin and the intent already chosen.
export function WhatNext({
  project,
  job,
  intent,
  readOnly,
  onIntent,
  onJourney,
  onOther,
}: {
  project: Project;
  /** The finished job this card continues from. */
  job: string;
  /** The intent the finished job started from, if it did: its template suggests what comes next. */
  intent?: string;
  readOnly: boolean;
  onIntent: (intent: string) => void;
  onJourney: () => void;
  /** Opens the order box with this job as origin and no intent chosen. */
  onOther: () => void;
}) {
  const m = useMessages();
  const intents = useQuery({
    queryKey: ["intents", project.id],
    queryFn: () => fetchIntents(project.id),
    staleTime: 30_000,
  });
  const all = intents.data ?? [];
  const { list: offered, highlighted } = offeredAfter(usable(all), all.find((i) => i.name === intent)?.next ?? []);
  const journeys = project.chains.filter((c) => !c.error);
  if (readOnly || !offered.length) return null;
  return (
    <section className="what-next" aria-label={m.job.whatNext}>
      <div className="what-next-text">
        <span className="strip-label">{m.job.whatNext}</span>
        <b>{m.job.whatNextTitle}</b>
        <Hint text={m.job.whatNextLead(job)} />
      </div>
      <Menu text={`${m.job.newFromThis} ▾`} labelText={m.job.newFromThis} buttonClass="button dark">
        {offered.map((i) => (
          <button key={i.name} type="button" role="menuitem" onClick={() => onIntent(i.name)}>
            {labelOf(i, m.chat.intentNames)}
            {i.name === highlighted ? <small>{m.job.suggestedNext}</small> : null}
          </button>
        ))}
        <button type="button" role="menuitem" onClick={onOther}>{m.job.otherThing}</button>
        {journeys.length ? (
          <button type="button" role="menuitem" onClick={onJourney}>
            {journeys.length === 1 ? m.job.prepareJourneyNamed(journeys[0].jobs.map((j) => j.name).join(" → ")) : m.job.prepareJourney}
            <small>{m.job.prepareJourneyNote}</small>
          </button>
        ) : null}
      </Menu>
    </section>
  );
}
