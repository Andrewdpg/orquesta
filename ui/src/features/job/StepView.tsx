import { isReportOnly } from "./reportOnly";
import { useState, type ReactNode } from "react";
import type { AreaFindings, Map, MapEditing, CombinationStep, Row } from "../../api";
import { cost, duration } from "../../lib/format";
import { countsLabel } from "./diff";
import { useMessages } from "../../i18n";
import type { Messages } from "../../i18n/types";
import type { VisibleFile } from "./artifacts";
import { groupKey, type SessionGroup } from "./steps";
import type { Point } from "./points";
import type { Visual } from "../plan/DagGraph";
import { Drawer } from "../../ui/Drawer";
import { findingsOf } from "../plan/findings";
import { MapEditor } from "../plan/MapEditor";
import { stepMeta, stepTitle } from "../plan/graph";

type RowState = "done" | "running" | "broken" | "queue";

function groupState(group: SessionGroup, job: Row): RowState {
  const last_run = group.runs.at(-1);
  if (job.stage === "halted" && last_run?.name === job.last_run) return "broken";
  const el = job.in_progress?.elements.find((e) => e.name === group.info.area || e.name === group.info.focus);
  return el && !el.ready ? "running" : "done";
}

type StepRow = { itemKey: string; name: string; state: RowState; note: string; group: SessionGroup | null; previous?: boolean; judge?: boolean };

function rowItems(step: CombinationStep | null, groups: SessionGroup[], map: Map | null, job: Row, m: Messages["job"]): StepRow[] {
  const ofGroup = (g: SessionGroup, name: string): StepRow => {
    const state = groupState(g, job);
    const seconds = g.runs.reduce((n, c) => n + c.seconds, 0);
    const note = state === "running" ? m.runningNote : state === "broken" ? m.brokeNote : `${duration(seconds)} · ${cost(g.runs.reduce((n, c) => n + c.cost_usd, 0))}`;
    return { itemKey: groupKey(g), name, state, note, group: g };
  };
  const focuses = step?.map_divergence ?? step?.divergence ?? [];
  const itemKeys: string[] = step?.researches ? (map?.areas ?? []).map((a) => a.name) : focuses;
  if (!itemKeys.length) return [...groups].reverse().map((g) => ofGroup(g, g.labelText));
  const order: Record<RowState, number> = { broken: 0, running: 1, done: 2, queue: 3 };
  const rows = itemKeys
    .flatMap((itemKey: string): StepRow[] => {
      const theirs = groups.filter((g) => g.info.area === itemKey || g.info.focus === itemKey).reverse();
      if (!theirs.length) {
        const area = map?.areas.find((a) => a.name === itemKey);
        const decision = area?.decision;
        const said = decision ? ((m.decisions as Record<string, string>)[decision] ?? decision) : m.noSubagent;
        const note = area?.agent ? `${said} · ${area.agent.model}` : said;
        return [{ itemKey, name: itemKey, state: "queue" as const, note, group: null }];
      }
      return theirs.map((g, i) => ({ ...ofGroup(g, i ? m.previousAttempt(itemKey) : itemKey), previous: i > 0 }));
    })
    .sort((a: StepRow, b: StepRow) => order[a.state] - order[b.state]);
  // The judge of a divergence reads the approaches after the last of them: it is always the last row.
  if (!step?.divergence?.length) return rows;
  const judge = groups.find((g) => g.info.kind === "judge");
  return [...rows, judge ? { ...ofGroup(judge, m.roleJudge), judge: true } : { itemKey: "judge", name: m.roleJudge, state: "queue" as const, note: m.judgeWaits, group: null, judge: true }];
}

/// The step selected in the graph: what it asks for, its subagents and its files. The selected subagent
/// shows its trail right below its row.
export function StepView({
  job,
  step,
  index,
  total,
  visual,
  points,
  groups,
  map,
  mapStep,
  stepFilesOf,
  lines,
  session,
  journey,
  onSelectSession,
  onViewFile,
  onActivity,
}: {
  job: Row;
  step: CombinationStep | null;
  index: number;
  total: number;
  visual: Visual;
  points: Point[];
  groups: SessionGroup[];
  map: Map | null;
  /** The map that waits for approval, if this step proposes or approves it, and what editing it needs. */
  mapStep: { projectId: string; edit: MapEditing; defaultAgent: string; confirm: string[]; digest: string; researched: string[]; findings: AreaFindings[]; parallel: number | null } | null;
  stepFilesOf: VisibleFile[];
  /** The lines the step added and took, if the job's record has them. */
  lines: { added: number; removed: number } | null;
  session: string | null;
  journey: ReactNode;
  onSelectSession: (itemKey: string | null) => void;
  onViewFile: (a: VisibleFile) => void;
  /** Goes to the Activity tab. */
  onActivity?: () => void;
  /** Two panes (subagents on the left, the picked one on the right) instead of one narrow column. */
}) {
  const all = useMessages();
  const m = all.job;
  const pm = all.plan;
  const [mapOpen, setMapOpen] = useState(false);
  const ready = rowItems(step, groups, map, job, m);
  const finished = points.filter((p) => p === "done").length;
  const queue = points.filter((p) => p === "queue").length;
  const title = step ? stepTitle(step) : m.stepDefault;
  const meta = step ? stepMeta(step) : "";

  const runs = groups.flatMap((g) => g.runs);
  const tools = runs.reduce((n, r) => n + r.tools, 0);
  const touched = new Set(runs.flatMap((r) => r.files)).size;
  const spent = runs.reduce((n, r) => n + r.cost_usd, 0);
  const now = runs.at(-1)?.last ?? "";
  const agent = [step?.harness, step?.model].filter(Boolean).join(" · ");

  const divergent = step?.divergence?.length ?? 0;
  const headPart = (
    <section className="step-part">
      <div className="k">{m.stepOf(index + 1, total)}</div>
      <div className="step-title-row">
        <h3>{title}</h3>
        <span className={`step-status ${visual}`} title={m.stepStatus[visual]}><i aria-hidden="true" />{m.stepStatus[visual]}</span>
      </div>
      {divergent ? <p><span className="chip">{m.divergenceChip(divergent)}</span></p> : null}
      {step?.task ? <p className="step-task" title={step.task}>{step.task}</p> : null}
      {step?.approves ? (
        <p>
          {m.approvesStep(step.approves)}{" "}
          {visual === "done" ? m.approvedAlready : visual === "wait" ? m.decisionBelow : m.notReachedYet}
        </p>
      ) : null}
      {isReportOnly(step) ? <p><span className="chip" title={m.reportOnlyHint}>{m.reportOnly}</span></p> : null}
      {meta && !step?.approves && !runs.length ? <p className="grey">{meta}</p> : null}
      {visual === "broken" ? <p className="broken-text">{m.stepHalted}</p> : null}
    </section>
  );
  const factsPart = (
    <>
      <section className="step-part">
        {runs.length ? (
          <dl className="step-facts">
            {agent && !step?.approves ? <div className="span-all"><dt>{m.factAgent}</dt><dd>{agent}</dd></div> : null}
            <div><dt>{m.factTools}</dt><dd>{tools}</dd></div>
            <div><dt>{m.factFiles}</dt><dd>{touched}{lines ? <> <span className="diff-counts">{countsLabel(lines.added, lines.removed)}</span></> : null}</dd></div>
            <div><dt>{m.factCost}</dt><dd>{cost(spent)}</dd></div>
          </dl>
        ) : null}
        {visual === "running" && now ? (
          <div className="step-now"><div className="k">{m.nowLabel}</div>{now}</div>
        ) : null}
        {onActivity && runs.length ? <button type="button" className="link" onClick={onActivity}>{m.seeActivity}</button> : null}
      </section>

    </>
  );
  const editable = mapStep && map && (mapStep.edit === "before_approval" || mapStep.edit === "after_approval");
  const mapPart = (
    <>
      {mapStep && map ? (
        <section className="step-part">
          {mapStep.edit === "running" ? <p className="grey">{m.mapRunning}</p> : null}
          {editable ? <button type="button" className="button dark" onClick={() => setMapOpen(true)}>{m.editMap(map.areas.length)}</button> : null}
          {editable && mapOpen ? (
            <Drawer title={pm.researchMap} closeLabel={m.closePanel} onClose={() => setMapOpen(false)}>
              <MapEditor
                projectId={mapStep.projectId}
                job={job.job}
                map={map}
                defaultAgent={mapStep.defaultAgent}
                confirm={mapStep.confirm}
                digest={mapStep.digest}
                afterApproval={mapStep.edit === "after_approval"}
                researched={mapStep.researched}
                findings={mapStep.findings}
                parallel={mapStep.parallel}
              />
            </Drawer>
          ) : null}
        </section>
      ) : null}
    </>
  );
  const rowNote = (f: StepRow): string => {
    const n = f.group?.info.area ? findingsOf(mapStep?.findings ?? [], f.group.info.area).length : 0;
    return n ? `${pm.mapEditor.findings(n)} · ${f.note}` : f.note;
  };
  const picked = session && journey ? ready.find((f) => f.itemKey === session && f.group) ?? null : null;
  const row = (f: StepRow) => {
    const on = f.group !== null && f.itemKey === session;
    return (
      <div key={f.itemKey}>
        {f.group ? (
          <button type="button" className={`sa ${f.state}${on ? " on" : ""}${f.judge ? " judge" : ""}`} onClick={() => onSelectSession(on ? null : f.itemKey)}>
            <span className="pt" aria-hidden="true" />
            <span>{f.name}</span>
            <small>{rowNote(f)}</small>
          </button>
        ) : (
          <div className={`sa queue${f.judge ? " judge" : ""}`}>
            <span className="pt" aria-hidden="true" />
            <span>{f.name}</span>
            <small>{f.note}</small>
          </div>
        )}
      </div>
    );
  };
  const listPart = (
    <>
      {ready.length ? (
        <section className="step-part">
          <div className="k sec-head">
            {step?.researches && map
              ? m.areasCount(map.areas.length)
              : divergent
                ? m.focusHeading
                : m.subagentsHeading(points.length && visual === "running" ? m.ofCount(finished, points.length) : String(ready.filter((f) => f.group).length))}
          </div>
          {ready.map(row)}
          {queue && visual === "running" ? <p className="grey">{m.moreInQueue(queue)}</p> : null}
        </section>
      ) : null}

    </>
  );
  const filesPart = (
    <>
      {stepFilesOf.length ? (
        <section className="step-part">
          <div className="k sec-head">{m.stepFiles}</div>
          <div className="step-files">
            {stepFilesOf.map((a) => (
              <button key={`${a.area}-${a.path}`} type="button" className="link" onClick={() => onViewFile(a)}>{a.path}</button>
            ))}
          </div>
        </section>
      ) : null}
    </>
  );

  if (picked) {
    return (
      <section className="step-part">
        <button type="button" className="rec-back" onClick={() => onSelectSession(null)}>← {title}</button>
        <h3>{picked.name}</h3>
        {journey}
      </section>
    );
  }

  return (
    <>
      {headPart}
      {factsPart}
      {mapPart}
      {listPart}
      {filesPart}
    </>
  );
}
