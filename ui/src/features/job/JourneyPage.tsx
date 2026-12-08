import { useState } from "react";
import type { OriginRef, Project, Row } from "../../api";
import type { Route } from "../../lib/routes";
import { useMessages } from "../../i18n";
import { projectStyle } from "../../lib/color";
import { Canvas, type TreeNode, type Visual } from "../plan/DagGraph";
import { stageLabel } from "./voice";
import { component, intentLabel, layout, leaves, neighbors, stateWord, tone, type Neighbor } from "./journey";

const VISUAL = { approved: "done", halted: "broken", running: "running", idle: "pending" } as const satisfies Record<ReturnType<typeof tone>, Visual>;
const MARK = { approved: "✓ ", halted: "■ ", running: "● ", idle: "" } as const;

/// The whole journey of a job on the same canvas as the flow: a node per job, an arrow from each job to the ones that
/// continue it, and a «What next?» node beside each approved job nothing continues. Choosing a job shows its
/// neighbors on the side; opening it goes there.
export function JourneyPage({
  projects,
  index,
  here,
  onGo,
}: {
  projects: Project[];
  /** The position of the project in the workspace: it sets the hue of its nodes. */
  index: number;
  here: OriginRef;
  onGo: (r: Route) => void;
}) {
  const m = useMessages();
  const jobs = component(projects, here);
  const ref = (r: Row): OriginRef => ({ project: r.project ?? "", job: r.job });
  const key = (r: OriginRef) => `${r.project}/${r.job}`;
  const base = layout(jobs);
  const open = leaves(jobs);
  const waves = base.waves.map((w) => [...w]);
  const dependencies = { ...base.dependencies };
  const words = { approved: m.job.stateApproved, halted: m.job.stateHalted, running: m.job.stateRunning };
  const stateLine = (r: Row | null) =>
    r ? `${MARK[tone(r)]}${stateWord(r, words, stageLabel)}${tone(r) === "running" && r.steps_total ? ` · ${m.job.stateStep(Math.min(r.cursor + 1, r.steps_total), r.steps_total)}` : ""}` : "";
  const nodes: TreeNode[] = jobs.map((r, index) => ({
    itemKey: key(ref(r)),
    index,
    title: r.job,
    kind: intentLabel(r.intent, m.chat.intentNames) ?? undefined,
    sub: stateLine(r),
    visual: VISUAL[tone(r)],
    gate: false,
    points: [],
  }));
  for (const r of open) {
    const k = key(ref(r));
    const at = waves.findIndex((w) => w.includes(k));
    const id = `next:${k}`;
    (waves[at + 1] ??= []).push(id);
    dependencies[id] = [k];
    nodes.push({ itemKey: id, index: nodes.length, title: m.job.journeyNext, sub: "", visual: "pending", gate: false, points: [], placeholder: true });
  }
  const [chosen, setChosen] = useState<OriginRef>(here);
  const row = jobs.find((r) => key(ref(r)) === key(chosen)) ?? null;
  const near = neighbors(projects, chosen);
  const halted = near.from.filter((n) => tone(n.row) === "halted").map((n) => n.job);
  const goto = (r: OriginRef) => onGo({ route: "job", project: r.project ?? "", job: r.job, plan: false });
  const line = (n: Neighbor) => (
    <span key={key(n)} className={tone(n.row) === "halted" ? "broken-text" : undefined}>{MARK[tone(n.row)]}{n.job}{tone(n.row) === "halted" ? <span className="grey"> · {m.job.stateHalted}</span> : null}</span>
  );

  return (
    <div className="journey-page" style={projectStyle(index)}>
      <header className="journey-head">
        <button type="button" className="journey-back" onClick={() => goto(here)}>← {here.job}</button>
        <h1>{m.job.journeyTitle(jobs.length)}</h1>
        <span className="grey journey-help">{m.job.journeyHelp}</span>
        <span className="grey journey-legend">{m.job.journeyLegend}</span>
      </header>
      <div className="journey-body">
        <Canvas
          nodes={nodes}
          waves={waves}
          dependencies={dependencies}
          selected={nodes.findIndex((n) => n.itemKey === key(chosen))}
          onSelect={(i) => {
            const picked = nodes[i];
            if (!picked) return;
            // A «What next?» node opens its job, where the choices are.
            if (picked.itemKey.startsWith("next:")) return goto(ref(open[i - jobs.length]));
            setChosen(ref(jobs[i]));
          }}
          legend={false}
          minimap={false}
        />
        {row ? (
          <aside className="journey-side" aria-label={m.job.journey}>
            <div>
              <div className="k">{intentLabel(row.intent, m.chat.intentNames)}</div>
              <h2>{row.job}</h2>
              <p className="grey">{stageLabel(row.stage as Parameters<typeof stageLabel>[0])}{row.module ? ` · ${m.job.journeyModule(row.module)}` : ""}</p>
            </div>
            <div>
              <div className="k">{m.job.journeyComesFrom(near.from.length)}</div>
              <p>{near.from.length ? near.from.map(line) : <span className="grey">{m.job.journeyNoOrigin}</span>}</p>
            </div>
            <div>
              <div className="k">{m.job.journeyFollowsN(near.follows.length)}</div>
              <p>{near.follows.length ? near.follows.map(line) : <span className="grey">{m.job.journeyNoFollower}</span>}</p>
            </div>
            {halted.length && row.stage !== "approved" ? <p className="journey-warning" role="status">{m.job.journeyBlocked(row.job, halted.join(", "))}</p> : null}
            <button type="button" className="button primary" onClick={() => goto(chosen)}>{m.job.journeyOpen}</button>
          </aside>
        ) : null}
      </div>
    </div>
  );
}
