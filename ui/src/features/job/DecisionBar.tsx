import { useState } from "react";
import type { ActionRequest, Lock, Decision, Pending } from "../../api";
import { blocks } from "./blocks";
import { uiAction } from "../decisions/pending";
import { howLongAgo } from "../home/order";
import { cannotContinueNotice, lockPhrase, pendingPhrase, verb } from "./voice";
import { useMessages } from "../../i18n";
import { ModelSelect } from "../../ui/ModelSelect";

import type { Evidence } from "./jobView";

/// The actions that add an author step and accept another harness or model for it.
const takesAgent = (kind: string) => kind === "fix" || kind === "continue" || kind === "catch-up";

const isRejection = (a: string) => a === "reject_combination" || a === "reject_output";

/// The decision this task is waiting on, pinned below: the sentence, the evidence, the main verb and the other
/// outputs, each with what happens if you touch it.
export function DecisionBar({
  pending,
  readOnly,
  busy = false,
  rejections = 0,
  evidence = [],
  lock = null,
  plan,
  mapConfirm = [],
  blockedBy = [],
  decision = null,
  onAction,
  onReviewPlan,
}: {
  pending: Pending | null;
  readOnly: boolean;
  busy?: boolean;
  /** Permissions the agent asked for and was denied; it must be confirmed they were seen before continuing. */
  rejections?: number;
  evidence?: Evidence[];
  /** The live lock: while an agent is running, no action is offered. */
  lock?: Lock | null;
  /** If passed, this bar lives inside the plan: the main verb is «Approve plan» instead of going to review it. */
  plan?: { unsaved: boolean; requiresModels: boolean };
  /** The areas of the map waiting for approval whose agent the policy asks the person to confirm. */
  mapConfirm?: string[];
  /** The halted origins that keep the plan from being approved: the engine refuses it, this says why. */
  blockedBy?: string[];
  /** The decision that corresponds to the pending item, if it is a question. */
  decision?: Decision | null;
  /** Resolves to true if the engine accepted the action; the error was already reported outside. */
  onAction: (s: ActionRequest) => Promise<boolean>;
  onReviewPlan: () => void;
}) {
  const [seen, setSeen] = useState(false);
  const [seenBaselines, setSeenBaselines] = useState(false);
  const [modelsOk, setModelsOk] = useState(false);
  const [agentHarness, setAgentHarness] = useState<"" | "claude" | "opencode" | "agy">("");
  const [agentModel, setAgentModel] = useState("");
  const [pickingAgent, setPickingAgent] = useState(false);
  const [rejecting, setRejecting] = useState(false);
  const [reason, setReason] = useState("");
  const [output, setOutput] = useState<"answer" | "assumption" | "block" | null>(null);
  const [answer, setAnswer] = useState("");
  const [assumption, setAssumption] = useState("");
  const m = useMessages().job;

  if (lock) {
    return (
      <div className="decision">
        <div className="decision-text"><div className="x">{lockPhrase(lock, Math.floor(Date.now() / 1000))}</div></div>
      </div>
    );
  }

  if (!pending) {
    return (
      <div className="decision">
        <div className="decision-text"><div className="x">{m.nothingWaitsNow}</div></div>
      </div>
    );
  }

  const p = pending;
  const { phrase, broken } = pendingPhrase(p);
  const baselinesBroken = p.alternatives.some((a) => a.seen);
  const cannotContinue = cannotContinueNotice(p.action);
  const approvingPlan = Boolean(plan) && p.action === "approve_combination";
  const mapAsks = p.action === "approve_output" && mapConfirm.length > 0;
  const { approve: blockApprove, others: blocker, reject: blockReject } = blocks({ busy, rejections, seen, originHalted: blockedBy.length > 0, plan: plan ? { ...plan, modelsOk } : undefined });
  const questionId = typeof p.detail === "object" && p.detail && "question" in p.detail ? String((p.detail as { question: unknown }).question) : "";
  const ask = (action: string) => {
    const ui = uiAction(action);
    if (!ui || !p.project) return;
    // One click grants one review: the person decides each extra round, nothing runs by itself.
    if (ui.kind === "rounds") {
      void onAction({ project: p.project, action: "rounds", job: p.job, extra: 1, note: "" });
      return;
    }
    // The agent for the step that fix, continue and catch-up add: the job's, unless the person chose another.
    const agent = takesAgent(ui.kind) && agentHarness ? { harness: agentHarness, ...(agentModel ? { model: agentModel } : {}) } : {};
    const confirm = mapAsks && ui.kind === "approve" ? { confirm_models: modelsOk } : {};
    void onAction({ project: p.project, action: ui.kind, job: p.job, seen: seen || seenBaselines, ...agent, ...confirm } as ActionRequest);
  };
  const decideOn = (kind: "answer" | "assumption" | "delegate" | "research" | "block", text?: string) => {
    if (!questionId || !p.project) return;
    if (kind === "research") {
      void onAction({ project: p.project, action: "research", job: p.job, question: questionId });
      return;
    }
    void onAction({ project: p.project, action: "decide", job: p.job, question: questionId, output: kind, text, });
  };
  const approvePlan = () => {
    if (!p.project) return;
    void onAction({ project: p.project, action: "approve", job: p.job, confirm_models: plan?.requiresModels ?? false, seen });
  };
  const offersAgent = [p.action, ...p.alternatives.map((a) => a.action)].some((a) => {
    const ui = uiAction(a);
    return ui !== null && takesAgent(ui.kind);
  });
  const rejection = p.alternatives.find((a) => isRejection(a.action));
  // Asking for another review or going on without one are in the «Añadir» menu: the card keeps the main verb and the approval.
  const others = p.alternatives.filter((a) => !isRejection(a.action) && a.action !== "review" && a.action !== "continue");
  const primaryLabel = p.action === "approve_combination" ? (plan ? m.approvePlan : m.reviewPlan) : broken && p.action === "run" ? m.runAgain : p.action === "fix" ? m.fixWithAuthor : verb(p.action);
  const otherLabel = (action: string) => (p.action === "fix" && action === "approve_job" ? m.approveAnyway : verb(action));

  const optionButton = (itemKey: string, labelText: string, primary: boolean, onClick: (() => void) | null, command: string, text: string, locked = blocker) => (
    <div className="option" key={itemKey}>
      {onClick ? (
        <button type="button" title={text} className={`button${primary ? " primary" : ""}`} disabled={primary && p.action === "approve_combination" ? (plan ? blockApprove : busy) : locked} onClick={onClick}>
          {primary && busy ? m.actionInProgress : labelText}
        </button>
      ) : (
        <span className="grey">{m.terminalCommand(labelText)} <code>{command}</code></span>
      )}
      {onClick ? null : <small>{text}</small>}
    </div>
  );

  if (p.action === "decide") {
    const d = decision;
    const nowSeconds = Math.floor(Date.now() / 1000);
    const isDisabled = busy || !questionId;
    return (
      <div className={`decision${broken ? " broken" : ""}`}>
        <div className="decision-row">
          <div className="decision-text">
            <div className="eyebrow">{m.needsYou}</div>
            <div className="x">{phrase}</div>
            {d ? (
              <>
                <div className="y">{d.question}</div>
                <div className="y">
                  {m.dependsAndOpen(d.depends, howLongAgo(d.unix, nowSeconds))}
                  {d.level === "short" ? m.shortSuffix : ""}
                </div>
              </>
            ) : null}
            {readOnly ? <div className="y">{m.readOnlyTerminal}</div> : null}
          </div>
        </div>
        {readOnly ? null : (
          <div className="decision-question">
            <div className="decision-outputs">
              <button type="button" className="button primary" disabled={isDisabled} onClick={() => setOutput("answer")}>{m.verbs.decide_answer}</button>
              <button type="button" className="button" disabled={isDisabled} onClick={() => decideOn("delegate")}>{m.authorDecides}</button>
              <button type="button" className="button" disabled={isDisabled} onClick={() => setOutput("assumption")}>{m.chooseAssumption}</button>
            </div>
            {output === "answer" ? (
              <div className="decision-form">
                <textarea value={answer} onChange={(e) => setAnswer(e.target.value)} placeholder={m.yourAnswer} autoFocus />
                <div>
                  <button type="button" className="button primary" disabled={isDisabled || !answer.trim()} onClick={() => decideOn("answer", answer.trim())}>{m.verbs.decide_answer}</button>
                  <button type="button" className="button" onClick={() => setOutput(null)}>{m.cancel}</button>
                </div>
              </div>
            ) : null}
            {output === "assumption" ? (
              <div className="decision-form">
                {d?.options.length ? (
                  <div className="decision-options">
                    {d.options.map((o) => <button key={o} type="button" className="button" disabled={isDisabled} onClick={() => decideOn("assumption", o)}>{o}</button>)}
                  </div>
                ) : null}
                <textarea value={assumption} onChange={(e) => setAssumption(e.target.value)} placeholder={d?.options.length ? m.otherOption : m.assumptionPlaceholder} autoFocus />
                <div>
                  <button type="button" className="button primary" disabled={isDisabled || !assumption.trim()} onClick={() => decideOn("assumption", assumption.trim())}>{m.useAssumption}</button>
                  <button type="button" className="button" onClick={() => setOutput(null)}>{m.cancel}</button>
                </div>
              </div>
            ) : null}
          </div>
        )}
      </div>
    );
  }

  return (
    <div className={`decision${broken ? " broken" : ""}`}>
      <div className="decision-row">
        <div className="decision-text">
          <div className="eyebrow">{m.needsYou}</div>
          <div className="x">{phrase}</div>
          {cannotContinue ? <div className="y">{cannotContinue}</div> : null}
          {evidence.length ? (
            <div className="y">
              {m.lookAt}{" "}
              {evidence.map((e, i) =>
                e.openItem ? (
                  <button key={i} type="button" className="chip" onClick={e.openItem}>{e.text}</button>
                ) : (
                  <span key={i} className="chip">{e.text}</span>
                ),
              )}
            </div>
          ) : null}
          {blockedBy.length ? <div className="y">{m.waitsOnOrigins(blockedBy.join(", "))}</div> : null}
          {!readOnly && approvingPlan && plan!.unsaved ? <div className="y">{m.saveFirst}</div> : null}
          {!readOnly && approvingPlan && plan!.requiresModels ? (
            <label className="y seen">
              <input type="checkbox" checked={modelsOk} onChange={(e) => setModelsOk(e.target.checked)} /> {m.confirmModels}
            </label>
          ) : null}
          {!readOnly && mapAsks ? (
            <label className="y seen">
              <input type="checkbox" checked={modelsOk} onChange={(e) => setModelsOk(e.target.checked)} /> {m.confirmMapModels(mapConfirm.join(", "))}
            </label>
          ) : null}
          {readOnly ? <div className="y">{m.readOnlyTerminal}</div> : null}
          {!readOnly && rejections > 0 ? (
            <label className="y seen">
              <input type="checkbox" checked={seen} onChange={(e) => setSeen(e.target.checked)} /> {m.sawDenied(rejections)}
            </label>
          ) : null}
          {!readOnly && offersAgent ? (
            <div className="y seen">
              {pickingAgent || agentHarness ? (
                <>
                  <span>{m.agentFor}</span>{" "}
                  <select value={agentHarness} onChange={(e) => { setAgentHarness(e.target.value as typeof agentHarness); setAgentModel(""); }} disabled={busy}>
                    <option value="">{m.agentSame}</option>
                    <option value="claude">claude</option>
                    <option value="opencode">opencode</option>
                    <option value="agy">agy</option>
                  </select>
                  {agentHarness ? <ModelSelect harness={agentHarness} value={agentModel} onChange={setAgentModel} disabled={busy} /> : null}
                </>
              ) : (
                <button type="button" className="chip" onClick={() => setPickingAgent(true)}>{m.changeAgent}</button>
              )}
            </div>
          ) : null}
          {!readOnly && baselinesBroken ? (
            <label className="y seen">
              <input type="checkbox" checked={seenBaselines} onChange={(e) => setSeenBaselines(e.target.checked)} /> {m.sawBrokenBaselines}
            </label>
          ) : null}
        </div>
        {readOnly ? null : (
          <div className="decision-buttons">
            {optionButton("p", primaryLabel, true, p.action === "approve_combination" ? (plan ? approvePlan : onReviewPlan) : uiAction(p.action) ? () => ask(p.action) : null, p.command, p.consequence, baselinesBroken && p.action === "approve_job" ? !seenBaselines : blocker || (mapAsks && !modelsOk))}
            {others.map((a) => optionButton(a.action, otherLabel(a.action), false, uiAction(a.action) ? () => ask(a.action) : null, a.command, a.consequence, a.seen && !seenBaselines ? true : blocker))}
            {rejection ? optionButton("r", m.verbs.reject_combination, false, () => setRejecting(true), rejection.command, rejection.consequence, blockReject) : null}
          </div>
        )}
      </div>
      {rejecting && !readOnly ? (
        <div className="decision-rejection">
          <label htmlFor="motivo-rechazo">{m.whyReject}</label>
          <textarea id="motivo-rechazo" value={reason} onChange={(e) => setReason(e.target.value)} autoFocus />
          <div>
            <button
              type="button"
              className="button broken"
              disabled={!reason.trim() || busy}
              onClick={async () => {
                // If the engine does not record it, the reason stays written to retry.
                if (!p.project || !(await onAction({ project: p.project, action: "reject", job: p.job, reason: reason.trim() }))) return;
                setRejecting(false);
                setReason("");
              }}
            >
              {m.confirmReject}
            </button>
            <button type="button" className="button" onClick={() => setRejecting(false)}>{m.cancel}</button>
          </div>
        </div>
      ) : null}
    </div>
  );
}
