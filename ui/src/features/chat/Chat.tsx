import { useQuery } from "@tanstack/react-query";
import type { AreaFindings, RunDetail, Map, CombinationStep, Row } from "../../api";
import { fetchTrace } from "../../api";
import { cost, duration, dateOf, errorText } from "../../lib/format";
import {
  subagentFile,
  subagentLabel,
  subagentInfo,
  subagentTask,
} from "../job/subagents";
import type { VisibleFile } from "../job/artifacts";
import type { SessionGroup } from "../job/steps";
import { Markdown } from "../../ui/Markdown";
import { AreaFindingsList } from "../plan/AreaFindingsList";
import { findingsOf } from "../plan/findings";
import { msg, useMessages } from "../../i18n";

/// What the panel shows instead of the list when the detail of a turn is requested.
export type TurnView = { kind: "prompt" | "trace"; run: RunDetail };

function firstLine(text: string): string {
  const l = text.split(/\r?\n/).map((x) => x.trim()).find(Boolean) ?? "";
  return l.length > 220 ? `${l.slice(0, 219)}…` : l;
}

/// What was asked of a turn: the step's task takes precedence; the exact prompt, when it exists, goes separately.
function request(c: RunDetail, steps: CombinationStep[], task: string): { short: string; complete: string } {
  const ofStep = subagentTask(c, steps, task).trim();
  const complete = c.prompt?.trim() || ofStep;
  return { short: firstLine(ofStep || complete) || msg().chat.noInstruction, complete };
}

function Turno({
  c,
  steps,
  job,
  files,
  withRole,
  onViewFile,
  onVista,
}: {
  c: RunDetail;
  steps: CombinationStep[];
  job: Row;
  files: VisibleFile[];
  withRole: boolean;
  onViewFile: (a: VisibleFile) => void;
  onVista: (v: TurnView) => void;
}) {
  const m = useMessages().chat;
  const info = subagentInfo(c);
  const { short, complete } = request(c, steps, job.task);
  const file = subagentFile(info, files);
  const interrupted = c.state === "interrupted";
  const open = !c.closed;
  return (
    <div className="turn">
      {withRole ? <div className="l">{subagentLabel(info)} · {dateOf(c.when)}</div> : null}
      <div className="l">{m.asked}</div>
      <p>
        {short}{" "}
        {complete && complete !== short ? (
          <button type="button" className="link" onClick={() => onVista({ kind: "prompt", run: c })}>
            {c.prompt ? m.seePrompt : m.seeRequest}
          </button>
        ) : null}
      </p>
      <div className="l">{open && !interrupted ? m.responding : m.answered}</div>
      {c.final_text ? (
        <Markdown text={c.final_text} />
      ) : (
        <p className="grey">{interrupted ? m.interruptedBeforeAnswer : open ? m.notAnsweredYet : m.noClosingText}</p>
      )}
      {interrupted && c.interrupted_reason ? <p className="broken-text">{m.interruptedWith(c.interrupted_reason)}</p> : null}
      {c.files.length || c.commands.length ? (
        <>
          <div className="l">{m.touched}</div>
          <div className="touched">
            {c.files.map((a) => <code key={a}>{a}</code>)}
            {c.commands.map((a, i) => <code key={`${i}-${a}`}>$ {a}</code>)}
          </div>
        </>
      ) : null}
      <p className="grey turn-meta">
        {interrupted ? m.interrupted : open ? m.noClosure : `${duration(c.seconds)} · ${cost(c.cost_usd)}`} ·{" "}
        {m.tools(c.tools)}
        {c.errors ? <span className="broken-text"> · {m.errors(c.errors)}</span> : null}
        {c.rejections ? <span className="broken-text"> · {m.rejections(c.rejections)}</span> : null}
      </p>
      <p className="turn-actions">
        <button type="button" className="link" onClick={() => onVista({ kind: "trace", run: c })}>{m.viewTrace}</button>
        {file ? (
          <button type="button" className="link" onClick={() => onViewFile(file)}>{m.openFile(file.path.split("/").at(-1) ?? "")}</button>
        ) : null}
      </p>
    </div>
  );
}

/// The path of a subagent: each turn of its session, with what was asked, what was answered and what it touched.
export function Journey({
  group,
  steps,
  job,
  files,
  map,
  findings = [],
  onViewFile,
  onVista,
}: {
  group: SessionGroup;
  steps: CombinationStep[];
  job: Row;
  files: VisibleFile[];
  map: Map | null;
  /** What each researched area found; only an area's own record shows them. */
  findings?: AreaFindings[];
  onViewFile: (a: VisibleFile) => void;
  onVista: (v: TurnView) => void;
}) {
  const m = useMessages().chat;
  const area = map?.areas.find((a) => a.name === group.info.area) ?? null;
  const found = area ? findingsOf(findings, area.name) : [];
  const seconds = group.runs.reduce((n, c) => n + c.seconds, 0);
  const spent = group.runs.reduce((n, c) => n + c.cost_usd, 0);
  const tools = group.runs.reduce((n, c) => n + c.tools, 0);
  const errors = group.runs.reduce((n, c) => n + c.errors, 0);
  return (
    <div className="rec">
      <dl className="step-facts rec-facts">
        {area ? <div><dt>{m.factFindings}</dt><dd>{found.length}</dd></div> : null}
        {area ? <div><dt>{m.factQuestions}</dt><dd>{area.questions.length}</dd></div> : null}
        <div><dt>{m.factTime}</dt><dd>{duration(seconds)}</dd></div>
        <div><dt>{m.factCost}</dt><dd>{cost(spent)}</dd></div>
        <div><dt>{m.factTools}</dt><dd>{tools}{errors ? <span className="broken-text"> · {m.errors(errors)}</span> : null}</dd></div>
      </dl>
      {found.length ? (
        <section className="rec-sec">
          <h4 className="rec-h">{m.findingsHeading(found.length)}</h4>
          <AreaFindingsList findings={found} compact />
        </section>
      ) : null}
      {area?.questions.length ? (
        <section className="rec-sec">
          <h4 className="rec-h">{m.questionsHeading(area.questions.length)}</h4>
          <ol className="rec-questions">{area.questions.map((q, i) => <li key={i}><b>{i + 1}</b><span>{q}</span></li>)}</ol>
        </section>
      ) : null}
      {area?.why ? (
        <section className="rec-sec">
          <h4 className="rec-h">{m.whyArea}</h4>
          <Markdown text={area.why} />
        </section>
      ) : null}
      {group.runs.map((c) => (
        <Turno
          key={c.name}
          c={c}
          steps={steps}
          job={job}
          files={files}
          withRole={group.runs.length > 1}
          onViewFile={onViewFile}
          onVista={onVista}
        />
      ))}
    </div>
  );
}

export function PromptView({ c, steps, job }: { c: RunDetail; steps: CombinationStep[]; job: Row }) {
  const m = useMessages().chat;
  const step = subagentTask(c, steps, job.task).trim();
  return (
    <>
      <div className="k">{subagentLabel(subagentInfo(c))}</div>
      <h3>{c.prompt ? m.exactPrompt : m.whatWasAsked}</h3>
      <pre className="prompt">{c.prompt ?? step}</pre>
      {c.prompt && step && step !== c.prompt.trim() ? (
        <>
          <div className="k">{m.stepTask}</div>
          <pre className="prompt">{step}</pre>
        </>
      ) : null}
    </>
  );
}

export function TraceView({
  c,
  projectId,
  job,
  files,
  onViewFile,
}: {
  c: RunDetail;
  projectId: string;
  job: Row;
  files: VisibleFile[];
  onViewFile: (a: VisibleFile) => void;
}) {
  const m = useMessages().chat;
  const info = subagentInfo(c);
  const file = subagentFile(info, files);
  const trace = useQuery({
    queryKey: ["trace", projectId, job.job, c.name],
    queryFn: () => fetchTrace(projectId, job.job, c.name),
  });
  return (
    <>
      <div className="k">{subagentLabel(info)} · {c.session ? m.session(c.session.slice(0, 12)) : m.noSession} · {dateOf(c.when)}</div>
      <h3>{m.trace}</h3>
      {trace.isPending ? <p className="grey">{m.readingTrace}</p> : null}
      {trace.isError ? <p className="broken-text">{m.traceFailed(errorText(trace.error))}</p> : null}
      {trace.data ? (
        trace.data.events.length ? (
          <ol className="trace">
            {trace.data.events.map((e, i) =>
              e.kind === "text" ? (
                <li key={i}><Markdown text={e.text ?? ""} /></li>
              ) : (
                <li key={i} className={`tool${e.error ? " error" : ""}`}>
                  <b>{e.tool}</b>{e.state ? <span className="grey"> · {e.state}</span> : null}
                  <code>{e.summary}</code>
                </li>
              ),
            )}
          </ol>
        ) : (
          <p className="grey">{m.noNarration}</p>
        )
      ) : null}
      {trace.data?.truncated ? <p className="grey">{m.truncated(trace.data.events.length, trace.data.total)}</p> : null}
      {file ? (
        <button type="button" className="link" onClick={() => onViewFile(file)}>{m.openFile(file.path)}</button>
      ) : null}
    </>
  );
}
