import { errorText } from "../../lib/format";
import { useRef, useState, type FormEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import { fetchIntents, type ActionRequest, type OriginRequest, type Project } from "../../api";
import { IntentChips, WhatWillHappen } from "./IntentChips";
import { usable } from "./intents";
import { partOfOptions } from "./partOf";
import { routes } from "../plan/fields";
import { projectStyle } from "../../lib/color";
import { ModelSelect } from "../../ui/ModelSelect";
import { ModuleSelect } from "../../ui/ModuleSelect";
import { useDismiss } from "../../ui/useDismiss";
import { Hint } from "../../ui/Hint";
import { useMessages } from "../../i18n";
import { parsePaths } from "../job/scopeText";

function dateId(prefix: string): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  const randomPart = Math.random().toString(36).slice(2, 5);
  return `${prefix}-${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}-${randomPart}`;
}

type SendMode = "direct" | "agent";

type Form = {
  writes: string; context: string; maxCost: string; requireVerification: boolean;
  scopeInside: string; scopeOutside: string; scopeContext: string; worktree: string; worktreeBase: string;
};
const EMPTY_FORM: Form = { writes: "", context: "", maxCost: "", requireVerification: false, scopeInside: "", scopeOutside: "", scopeContext: "", worktree: "", worktreeBase: "" };

const BASE_INTENT = "build";

const NOTE: Record<SendMode, "noteDirect" | "noteAgent"> = { direct: "noteDirect", agent: "noteAgent" };

export type PlanManualArgs = { project: Project; module: string | null; planId: string; base: string; model: string };

// The payloads are the same ones the old new-action form built; the caller decides where to go after launching.
export function PromptBox({
  projects,
  project: pinned = null,
  module: moduleRoute = null,
  onLaunch,
  onManualPlan,
  readOnly,
  initialPartOf = [],
  initialIntent,
  initialTask,
  initialProject,
  onCreateWorktree,
  compact = false,
}: {
  projects: Project[];
  project?: string | null;
  module?: string | null;
  onLaunch: (s: ActionRequest) => Promise<unknown>;
  onManualPlan: (args: PlanManualArgs) => void;
  readOnly: boolean;
  /** Origins already chosen when the box opens, e.g. from «Continue in another job». */
  initialPartOf?: OriginRequest[];
  /** The intent chip already chosen (from «What next?»). */
  initialIntent?: string;
  /** The task already written (from the quick question). */
  initialTask?: string;
  /** The project the box starts in when none is pinned (from the quick question). */
  initialProject?: string;
  /** «In a new worktree»: creates it first and returns its project's id, where the job goes. */
  onCreateWorktree?: (project: string, branch: string, base?: string) => Promise<string>;
  /** The project page's version: chips and one line, everything else under «Advanced». */
  compact?: boolean;
}) {
  const m = useMessages().chat;
  const mp = useMessages().project;
  const ms = useMessages().job.scope;
  const available = projects.filter((p) => !p.error);
  // A box that continues a job starts in that job's project: its intents and its origin are there.
  const first = pinned ?? initialProject ?? initialPartOf[0]?.project;
  const [projectId, setProjectId] = useState(available.find((p) => p.id === first)?.id ?? available[0]?.id ?? "");
  // With a fixed, broken project it does not fall back to another: the project screen shows the error.
  const project = pinned ? available.find((p) => p.id === pinned) : (available.find((p) => p.id === projectId) ?? available[0]);

  const [task, setTask] = useState(initialTask ?? "");
  const [module, setModule] = useState(() => (pinned ? (moduleRoute ?? "") : ""));
  const [harness, setHarness] = useState("claude");
  // The person's pick; until then the project's own default (its policy, or the built-in one).
  const [picked, setModel] = useState<string | null>(null);
  const model = picked ?? project?.default_model ?? "";
  const [partOf, setPartOf] = useState<OriginRequest[]>(initialPartOf);
  // The text and limit fields of the box; scopeX are the job's scope (optional, one project-relative path per line).
  const [form, setForm] = useState(EMPTY_FORM);
  const set = (patch: Partial<Form>) => setForm((f) => ({ ...f, ...patch }));
  const { writes, context, maxCost, requireVerification, scopeInside, scopeOutside, scopeContext, worktree, worktreeBase } = form;
  const [advanced, setAdvanced] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  useDismiss(advanced, wrap, () => setAdvanced(false));
  const [error, setError] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  // One way to launch: the send button does what «How to start» says.
  const [sendMode, setSendMode] = useState<SendMode>("direct");

  // The chip, if one is chosen: orquesta writes the plan from the template. None: the box as it always was.
  const [intent, setIntent] = useState<string | null>(initialIntent ?? BASE_INTENT);
  const [intentOptions, setIntentOptions] = useState<string[]>([]);
  const intents = useQuery({
    queryKey: ["intents", project?.id],
    queryFn: () => fetchIntents(project!.id),
    enabled: Boolean(project),
    staleTime: 30_000,
  });
  const asked = usable(intents.data ?? []).find((i) => i.name === intent);
  
  function changeProject(id: string) {
    setIntent(BASE_INTENT);
    setIntentOptions([]);
    setProjectId(id);
    setModule("");
    setError(null);
  }

  if (readOnly || !project) return null;

  async function launch(withPlan: boolean) {
    if (!project) return;
    setError(null);
    if (!task.trim()) return setError(m.needTask);
    if (!model.trim()) return setError(m.needModel);
    const labelText = module.trim() || null;
    const cap = maxCost.trim() ? Number(maxCost) : null;
    if (cap !== null && !(cap > 0)) return setError(m.badCap);
    const whereItWrites = routes(writes);
    const fromOutside = routes(context);
    const branch = onCreateWorktree ? worktree.trim() : "";
    setSending(true);
    try {
      // The worktree first: the job is created in its project, with the branch as the default module.
      const target = branch ? await onCreateWorktree!(project.id, branch, worktreeBase.trim() || undefined) : project.id;
      const requestData: ActionRequest = {
        action: "new",
        project: target,
        id: dateId("job"),
        task: task.trim(),
        harness,
        model: model.trim(),
        plan: asked ? false : withPlan,
        module: labelText ?? (branch || undefined),
        part_of: partOf,
        writes: !withPlan && !asked ? whereItWrites : [],
        context: !withPlan && !asked ? fromOutside : [],
        scope_inside: parsePaths(scopeInside),
        scope_outside: parsePaths(scopeOutside),
        scope_context: parsePaths(scopeContext),
        max_cost: cap ?? undefined,
        require_verification: requireVerification,
        intent: asked?.name,
        options: asked ? intentOptions : [],
      };
      await onLaunch(requestData);
      setTask("");
      setIntent(BASE_INTENT);
      setIntentOptions([]);
      setPartOf([]);
      // Why: harness/model/module/project survive a launch; only the task and what is specific to it clear.
      setForm(EMPTY_FORM);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSending(false);
    }
  }

  async function send(e: FormEvent) {
    e.preventDefault();
    await launch(sendMode === "agent");
  }

  const same = (a: OriginRequest, b: OriginRequest) => a.project === b.project && a.job === b.job;
  const offered = partOfOptions(projects).filter((o) => !partOf.some((x) => same(x, o)));
  const labelOf = (o: OriginRequest) => `${projects.find((p) => p.id === o.project)?.name ?? o.project} · ${o.job}`;

  const index = projects.findIndex((p) => p.id === project.id);

  const planByAgent = Boolean(asked) || sendMode === "agent";
  // «Empezar directo» is no intent at all; picking a chip again goes back to a plan an agent proposes.
  const plan = (byAgent: boolean) => {
    if (byAgent) {
      setSendMode("agent");
      setIntent((i) => i ?? BASE_INTENT);
    } else {
      setSendMode("direct");
      setIntent(null);
      setIntentOptions([]);
    }
  };

  return (
    <>
      <IntentChips intents={intents.data ?? []} chosen={intent} onChoose={setIntent} onOptions={setIntentOptions} disabled={sending} />
      <div className="box-wrap" ref={wrap}>
      <form className={`box${compact ? " compact" : ""}`} onSubmit={send} style={projectStyle(index)}>
        <textarea
          value={task}
          onChange={(e) => setTask(e.target.value)}
          placeholder={m.taskPlaceholder(project.name)}
          aria-label={m.taskLabel}
          rows={compact ? 1 : 4}
          disabled={sending}
        />
        <div className="box-foot">
          {pinned ? (
            compact ? null : <span className="chip"><span className="pt" />{project.name}</span>
          ) : (
            <label className="chip">
              <span className="pt" />
              <select value={project.id} onChange={(e) => changeProject(e.target.value)} disabled={sending} aria-label={m.project}>
                {available.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </select>
            </label>
          )}
          <button type="button" className="box-advanced" aria-expanded={advanced} onClick={() => setAdvanced(!advanced)}>
            {advanced ? `${m.advanced} ▾` : `${m.advanced} ▸`}
          </button>
          <button type="submit" className="box-go" disabled={sending || !task.trim() || !model.trim()} aria-label={planByAgent ? m.askPlan : m.startTask}>
            {sending ? "…" : m.start}
          </button>
        </div>
        {error ? <p className="box-error" role="alert">{error}</p> : null}
      </form>

      {advanced ? (
        <div className="box-panel pop" style={projectStyle(index)}>
          <section>
            <h3>{m.whoDoesIt}</h3>
            <div>
              <div className="field-label">{m.agentLabel}</div>
              <div className="box-seg" role="group" aria-label={m.agentLabel}>
                {["claude", "opencode", "agy"].map((h) => (
                  <button key={h} type="button" className={h === harness ? "on" : undefined} aria-pressed={h === harness} disabled={sending} onClick={() => setHarness(h)}>{h}</button>
                ))}
              </div>
            </div>
            <div>
              <div className="field-label">{m.modelLabel}</div>
              <ModelSelect harness={harness === "agy" ? "agy" : harness === "opencode" ? "opencode" : "claude"} value={model} onChange={setModel} disabled={sending} />
            </div>
            <div>
              <div className="field-label">{m.howPlanned}</div>
              <div className="box-seg" role="group" aria-label={m.howPlanned}>
                <button type="button" className={planByAgent ? "on" : undefined} aria-pressed={planByAgent} disabled={sending} onClick={() => plan(true)}>{m.agentProposes}</button>
                <button type="button" className={planByAgent ? undefined : "on"} aria-pressed={!planByAgent} disabled={sending} onClick={() => plan(false)}>{m.startDirect}</button>
              </div>
            </div>
          </section>

          <section>
            <h3>{m.whereWorks}</h3>
            {/* These only apply to launching directly: with «an agent proposes the plan», each step declares its own. */}
            {planByAgent ? null : (
              <>
                <label><span className="field-label">{m.writesIn}</span>
                  <input value={writes} onChange={(e) => set({ writes: e.target.value })} placeholder={m.writesPlaceholder} disabled={sending} />
                </label>
                <label><span className="field-label">{m.outside}</span>
                  <textarea value={context} onChange={(e) => set({ context: e.target.value })} placeholder={m.outsidePlaceholder} rows={2} disabled={sending} />
                </label>
              </>
            )}
            {onCreateWorktree ? (
              <>
                <label><span className="field-label">{m.inWorktree}</span>
                  <input value={worktree} onChange={(e) => set({ worktree: e.target.value })} placeholder={m.inWorktreePlaceholder} disabled={sending} />
                </label>
                {worktree.trim() ? (
                  <label><span className="field-label">{mp.baseLabel}</span>
                    <input value={worktreeBase} onChange={(e) => set({ worktreeBase: e.target.value })} placeholder={mp.basePlaceholder} disabled={sending} />
                  </label>
                ) : null}
              </>
            ) : null}
          </section>

          <section>
            <h3>{m.limitsAndOrder}</h3>
            {planByAgent ? null : (
              <label><span className="field-label">{m.maxCost}</span>
                <input value={maxCost} onChange={(e) => set({ maxCost: e.target.value })} inputMode="decimal" placeholder={m.noCap} disabled={sending} />
              </label>
            )}
            <div className="seen">
              <label><input type="checkbox" checked={requireVerification} onChange={(e) => set({ requireVerification: e.target.checked })} disabled={sending} /> {m.requireVerification}</label>
              <Hint text={m.requireVerificationHint} />
            </div>
            <div>
              <div className="field-label">{m.moduleLabel}</div>
              <ModuleSelect key={project.id} modules={project.modules} value={module} onChanged={setModule} disabled={sending} />
            </div>
            <div>
              <div className="field-label">{m.partOfOther}</div>
              <div className="box-chips">
                {partOf.map((o) => (
                  <span key={`${o.project}/${o.job}`} className="chip" title={m.partOfTitle}>
                    <span>{m.partOfChip(labelOf(o))}</span>
                    <button type="button" aria-label={m.remove(labelOf(o))} disabled={sending} onClick={() => setPartOf(partOf.filter((x) => !same(x, o)))}>×</button>
                  </span>
                ))}
                {offered.length ? (
                  <label className="chip">
                    <select
                      value=""
                      onChange={(e) => {
                        const o = offered[Number(e.target.value)];
                        if (o) setPartOf([...partOf, { project: o.project, job: o.job }]);
                      }}
                      disabled={sending}
                      aria-label={m.partOfOther}
                    >
                      <option value="">{m.partOfPick}</option>
                      {offered.map((o, i) => <option key={`${o.project}/${o.job}`} value={i}>{o.labelText}</option>)}
                    </select>
                  </label>
                ) : null}
              </div>
            </div>
          </section>

          <details className="box-scope">
            <summary>{ms.heading}</summary>
            <div className="box-fields">
              <label><span className="field-label">{ms.insideLabel}</span>
                <textarea value={scopeInside} onChange={(e) => set({ scopeInside: e.target.value })} placeholder={ms.insidePlaceholder} rows={2} disabled={sending} />
              </label>
              <label><span className="field-label">{ms.outsideLabel}</span>
                <textarea value={scopeOutside} onChange={(e) => set({ scopeOutside: e.target.value })} placeholder={ms.outsidePlaceholder} rows={2} disabled={sending} />
              </label>
              <label><span className="field-label">{ms.contextLabel}</span>
                <textarea value={scopeContext} onChange={(e) => set({ scopeContext: e.target.value })} placeholder={ms.contextPlaceholder} rows={2} disabled={sending} />
              </label>
              <p className="meta">{ms.hint}</p>
            </div>
          </details>

          {/* Building the plan by hand does not use the text: it goes separately, not through the send button. */}
          <div className="box-plan-row">
            <button
              type="button"
              className="button box-plan"
              disabled={sending}
              onClick={() => onManualPlan({ project, module: module.trim() || null, planId: dateId("plan"), base: ".", model })}
            >
              {m.manualPlan}
            </button>
            <span className="meta">{m.manualPlanDescription}</span>
          </div>
        </div>
      ) : null}
      </div>

      {compact ? null : <WhatWillHappen
        intents={intents.data ?? []}
        chosen={intent}
        options={intentOptions}
        onOptions={setIntentOptions}
        disabled={sending}
        fallback={m[NOTE[sendMode]]}
      />}
    </>
  );
}
