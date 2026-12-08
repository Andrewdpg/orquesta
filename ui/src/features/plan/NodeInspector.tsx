import { useState } from "react";
import type { Check } from "../../api";
import { advancedFields } from "./fields";
import { ModelSelect } from "../../ui/ModelSelect";
import { PathPicker } from "../../ui/PathPicker";
import { useMessages } from "../../i18n";
import { conditionOf, withCondition, type Condition } from "../templates/intentModel";
import {
  verificationsOf,
  nameError,
  stepOf,
  unique,
  type Shape,
  type TreeNode,
  type Session,
  type Kind,
} from "./planModel";

type Files = { options: string[]; loading: boolean; truncated: boolean; error: string | null };

/// A comma-separated list that is typed without each keystroke reformatting it.
// Why: `text` is not resynced from `value`; the parents remount the inspector with key={step} when the step changes.
function TextList({ value, onChange, ...rest }: { value: string[]; onChange: (v: string[]) => void; placeholder?: string; disabled: boolean }) {
  const [text, setText] = useState(value.join(", "));
  return (
    <input
      value={text}
      onChange={(e) => {
        setText(e.target.value);
        onChange(e.target.value.split(",").map((x) => x.trim()).filter(Boolean));
      }}
      {...rest}
    />
  );
}

function Verifications({ title, value, onChange, disabled }: { title: string; value: Check[]; onChange: (v: Check[]) => void; disabled: boolean }) {
  const m = useMessages().plan;
  const refresh = (i: number, patch: Partial<Check>) => onChange(value.map((c, j) => (j === i ? { ...c, ...patch } : c)));
  return (
    <div className="verifications">
      <div className="verifications-head">
        <span>{title}</span>
        <button type="button" className="link" onClick={() => onChange([...value, { name: "", command: "", wait: "pass" }])} disabled={disabled}>{m.addCheck}</button>
      </div>
      {value.map((c, i) => {
        const code = typeof c.wait === "object" && c.wait !== null ? c.wait.code : null;
        const wait = code === null && c.wait === "failure" ? "failure" : code === null ? "pass" : "code";
        return (
          <div className="verification" key={i}>
            <div className="verification-line">
              <input value={c.name} onChange={(e) => refresh(i, { name: e.target.value })} placeholder={m.namePlaceholder} aria-label={m.checkNameLabel(i + 1)} disabled={disabled} />
              <select
                value={wait}
                onChange={(e) => refresh(i, { wait: e.target.value === "code" ? { code: 0 } : (e.target.value as Check["wait"]) })}
                aria-label={m.checkWaitLabel(i + 1)}
                disabled={disabled}
              >
                <option value="pass">{m.waits.pass}</option>
                <option value="failure">{m.waits.failure}</option>
                <option value="code">{m.waits.code}</option>
              </select>
              {code !== null ? (
                <input type="number" value={code} onChange={(e) => refresh(i, { wait: { code: Number(e.target.value) } })} aria-label={m.checkCodeLabel(i + 1)} disabled={disabled} />
              ) : null}
              <button type="button" className="close" onClick={() => onChange(value.filter((_, j) => j !== i))} aria-label={m.removeCheck(i + 1)} disabled={disabled}>×</button>
            </div>
            <textarea rows={2} value={c.command} onChange={(e) => refresh(i, { command: e.target.value })} placeholder={m.commandPlaceholder} aria-label={m.checkCommandLabel(i + 1)} disabled={disabled} />
          </div>
        );
      })}
    </div>
  );
}

const ROLES = ["explore", "review", "fix"];

/// «Included» of a template's step: always, only with an option, or only without it.
function Inclusion({ value, options, disabled, onChange }: { value: Condition; options: { name: string; label: string }[]; disabled: boolean; onChange: (c: Condition) => void }) {
  const tm = useMessages().templates;
  const option = value.kind === "always" ? "" : value.option;
  return (
    <div className="field">
      <span>{tm.included}</span>
      <div className="field-grid">
        <select
          value={value.kind}
          aria-label={tm.included}
          onChange={(e) => {
            const kind = e.target.value as Condition["kind"];
            onChange(kind === "always" ? { kind } : { kind, option: option || options[0]?.name || "" });
          }}
          disabled={disabled}
        >
          <option value="always">{tm.always}</option>
          <option value="when" disabled={!options.length}>{tm.withOption}</option>
          <option value="unless" disabled={!options.length}>{tm.withoutOption}</option>
        </select>
        <select
          value={option}
          aria-label={tm.pickOption}
          onChange={(e) => value.kind !== "always" && onChange({ kind: value.kind, option: e.target.value })}
          disabled={disabled || value.kind === "always"}
        >
          <option value="">{tm.pickOption}</option>
          {options.map((o) => <option key={o.name} value={o.name}>{o.label || o.name}</option>)}
        </select>
      </div>
    </div>
  );
}

/// A node's panel in the editor: the basic fields in view and, below, "Advanced options" with
/// only the fields that apply to that kind of step.
export function NodeInspector({
  node,
  nodes,
  isBlocked,
  files,
  onPatch,
  onDelete,
  onConnect,
  template,
}: {
  node: TreeNode;
  nodes: TreeNode[];
  isBlocked: boolean;
  files: Files;
  onPatch: (patch: Partial<TreeNode>) => void;
  onDelete: () => void;
  onConnect: () => void;
  /// The step is one of a template's: it names a role instead of a model, it is in the plan always or
  /// only with an option, and its connections may be locked (see `chainLocked`).
  template?: { options: { name: string; label: string }[]; locked: boolean };
}) {
  const m = useMessages().plan;
  const tm = useMessages().templates;
  const applies = new Set(advancedFields(stepOf(node)));
  const extra = node.extra;
  const setExtra = (itemKey: string, value: unknown) => {
    const newValue = { ...extra };
    if (value === undefined) delete newValue[itemKey];
    else newValue[itemKey] = value;
    onPatch({ extra: newValue });
  };
  const toggleDivergence = (on: boolean) => {
    const { divergence: _d, map_divergence: _m, ...rest } = extra;
    onPatch({ extra: on ? { ...rest, divergence: [] } : rest });
  };
  const text = (itemKey: string) => (typeof extra[itemKey] === "string" ? (extra[itemKey] as string) : "");
  const ready = (itemKey: string) => (Array.isArray(extra[itemKey]) ? (extra[itemKey] as string[]) : []);
  const mark = (itemKey: string, labelText: string) => (
    <label className="review-check">
      <input type="checkbox" checked={extra[itemKey] === true} onChange={(e) => setExtra(itemKey, e.target.checked ? true : undefined)} disabled={isBlocked} /> {labelText}
    </label>
  );
  const field = (itemKey: string, labelText: string, placeholder?: string) => (
    <label className="field">
      <span>{labelText}</span>
      <input value={text(itemKey)} onChange={(e) => setExtra(itemKey, e.target.value)} placeholder={placeholder} disabled={isBlocked} />
    </label>
  );
  const nameErrorText = nameError(node, nodes, Boolean(template));
  const isApproval = node.kind === "gate";
  const researches = extra.researches != null;
  const diverge = extra.divergence != null || extra.map_divergence != null;

  return (
    <div className="setting-form insp">
      <h3 className="eyebrow">{m.editingStep}</h3>
      <label className="field">
        <span>{m.name}</span>
        <input value={node.name} onChange={(e) => onPatch({ name: e.target.value })} disabled={isBlocked} />
        {nameErrorText ? <small className="broken-text">{nameErrorText}</small> : null}
      </label>
      <label className="field">
        <span>{m.kind}</span>
        <select
          value={node.kind}
          onChange={(e) => {
            const kind = e.target.value as Kind;
            onPatch({ kind, ...(kind === "gate" ? { task: "", writes: [], produces: [] } : { approves: "" }) });
          }}
          disabled={isBlocked}
        >
          <option value="agent">{m.agentStep}</option>
          <option value="gate">{m.yourApproval}</option>
        </select>
      </label>

      {template ? <Inclusion value={conditionOf(node)} options={template.options} disabled={isBlocked} onChange={(c) => onPatch({ extra: withCondition(extra, c) })} /> : null}

      {isApproval ? (
        <label className="field">
          <span>{m.approvesFilesOf}</span>
          <select value={node.approves} onChange={(e) => onPatch({ approves: e.target.value })} disabled={isBlocked}>
            <option value="">{m.pickStep}</option>
            {nodes.filter((n) => n.kind === "agent" && n.key !== node.key).map((n) => (
              <option key={n.key} value={n.key} disabled={!n.produces.length}>
                {n.name}
                {n.produces.length ? "" : ` · ${m.leavesNoFiles}`}
              </option>
            ))}
          </select>
        </label>
      ) : (
        <>
          {template ? (
            <label className="field">
              <span>{tm.role}</span>
              <select value={text("role")} onChange={(e) => setExtra("role", e.target.value || undefined)} disabled={isBlocked}>
                <option value="">{tm.roleNone}</option>
                {ROLES.map((r) => <option key={r} value={r}>{r}</option>)}
              </select>
              <small>{tm.roleHelp}</small>
            </label>
          ) : (
          <div className="field-grid">
            <label className="field">
              <span>{m.agent}</span>
              <select value={node.harness} onChange={(e) => onPatch({ harness: e.target.value as TreeNode["harness"] })} disabled={isBlocked}>
                <option value="claude">claude</option>
                <option value="opencode">opencode</option>
              </select>
            </label>
            <label className="field">
              <span>{m.model}</span>
              <ModelSelect harness={node.harness} value={node.model} onChange={(model) => onPatch({ model })} disabled={isBlocked} />
            </label>
          </div>
          )}
          <label className="field">
            <span>{m.task}</span>
            <textarea rows={5} value={node.task} onChange={(e) => onPatch({ task: e.target.value })} disabled={isBlocked} />
          </label>
          <PathPicker label={m.writesWhere} valuesList={node.writes} options={files.options} onChange={(x) => onPatch({ writes: x })} loading={files.loading} truncated={files.truncated} error={files.error} disabled={isBlocked} />
          {!node.writes.length && (node.shape === "review" || text("role") === "review") ? <small className="broken-text">{m.reviewWritesEmpty}</small> : null}
          <PathPicker label={m.producesFor} valuesList={node.produces} options={files.options} onChange={(x) => onPatch({ produces: x })} loading={files.loading} truncated={files.truncated} error={files.error} disabled={isBlocked} />
          <Verifications title={m.checksBefore} value={verificationsOf(extra.before)} onChange={(v) => setExtra("before", v)} disabled={isBlocked} />
          <Verifications title={m.checksAfter} value={verificationsOf(extra.after)} onChange={(v) => setExtra("after", v)} disabled={isBlocked} />
        </>
      )}

      {template?.locked ? null : <div className="field">
        <span>{m.comesAfter}</span>
        {nodes.filter((n) => n.key !== node.key).map((n) => {
          const isTarget = isApproval && node.approves === n.key;
          return (
            <label className="review-check" key={n.key}>
              <input
                type="checkbox"
                checked={isTarget || node.deps.includes(n.key)}
                disabled={isBlocked || isTarget}
                onChange={(e) => onPatch({ deps: e.target.checked ? unique([...node.deps, n.key]) : node.deps.filter((x) => x !== n.key) })}
              />
              {n.name}
              {isTarget ? ` · ${m.isWhatYouApprove}` : ""}
            </label>
          );
        })}
        {!isBlocked && nodes.length > 1 ? <button type="button" className="link" onClick={onConnect}>{m.connectFromGraph}</button> : null}
        {!nodes.some((n) => n.key !== node.key) ? <small>{m.onlyStep}</small> : null}
      </div>}

      {!isApproval ? (
        <details className="advanced">
          <summary>{m.advancedOptions}</summary>
          {applies.has("session") ? (
            <label className="field">
              <span>{m.agentContext}</span>
              <select value={node.session} onChange={(e) => onPatch({ session: e.target.value as Session })} disabled={isBlocked}>
                <option value="new">{m.sessions.new}</option>
                <option value="author">{m.sessions.author}</option>
              </select>
            </label>
          ) : null}
          {applies.has("shape") ? (
            <label className="field">
              <span>{m.outputType}</span>
              <select value={node.shape} onChange={(e) => onPatch({ shape: e.target.value as Shape })} disabled={isBlocked}>
                <option value="free">{m.shapes.free}</option>
                <option value="review">{m.shapes.review}</option>
                <option value="answer">{m.shapes.answer}</option>
              </select>
            </label>
          ) : null}
          <div className="field">
            <span>{m.whatStepDoes}</span>
            {mark("instrument", m.measuresInstrument)}
            {mark("experiment", m.experiment)}
            {mark("proposes_map", m.proposesMap)}
            {mark("proposes_structure", m.proposesStructure)}
            <label className="review-check">
              <input type="checkbox" checked={researches} onChange={(e) => setExtra("researches", e.target.checked ? "" : undefined)} disabled={isBlocked} /> {m.investigatesAreas}
            </label>
            <label className="review-check">
              <input
                type="checkbox"
                checked={diverge}
                onChange={(e) => toggleDivergence(e.target.checked)}
                disabled={isBlocked}
              />{" "}
              {m.divergesIn}
            </label>
          </div>
          {applies.has("measures") ? field("measures", m.measures, "instrument-traceability") : null}
          {applies.has("research") ? field("researches", m.researchesMap, "propose-map") : null}
          {applies.has("freezes") ? (
            <label className="field">
              <span>{m.freezesComma}</span>
              <TextList value={ready("freezes")} onChange={(v) => setExtra("freezes", v)} placeholder="docs/diseno" disabled={isBlocked} />
            </label>
          ) : null}
          {applies.has("mutation") ? field("mutation", m.mutation, "cargo mutants {files}") : null}
          {applies.has("divergence") ? (
            <>
              {extra.divergence != null ? (
                <label className="field">
                  <span>{m.focusesComma}</span>
                  <TextList value={ready("divergence")} onChange={(v) => setExtra("divergence", v)} placeholder={m.divergencePlaceholder} disabled={isBlocked} />
                </label>
              ) : null}
              {extra.map_divergence != null ? (
                <label className="field">
                  <span>{m.focusesMapComma}</span>
                  <TextList value={ready("map_divergence")} onChange={(v) => setExtra("map_divergence", v)} placeholder={m.mapDivergencePlaceholder} disabled={isBlocked} />
                </label>
              ) : null}
            </>
          ) : null}
          {extra.structure != null ? field("structure", m.structureField) : null}
          {extra.deliverable != null ? field("deliverable", m.deliverable) : null}
          {extra.role != null && !template ? field("role", m.role) : null}
        </details>
      ) : null}

      {!isBlocked ? <button type="button" className="button broken" onClick={onDelete}>{m.removeStep}</button> : null}
    </div>
  );
}
