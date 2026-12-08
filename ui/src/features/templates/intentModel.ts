import type { CombinationStep } from "../../api";
import { msg } from "../../i18n/index.ts";
import { nodesFrom, stepsOf, validate, validName, type TreeNode } from "../plan/planModel.ts";

export type OptionDoc = { name: string; label: string; description: string };

/// An intent as the editor holds it: the data of the file, with its steps as the plan editor's nodes.
/// `rest` is what the editor does not own (`requires`, `fallback`…) and must not lose.
export type IntentDoc = {
  label: string;
  description: string;
  options: OptionDoc[];
  rest: Record<string, unknown>;
  nodes: TreeNode[];
};

export type Condition = { kind: "always" } | { kind: "when" | "unless"; option: string };

const obj = (v: unknown): Record<string, unknown> | null => (v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null);
const str = (v: unknown): string => (typeof v === "string" ? v : "");

/// The doc of a `definition` the server gave, or `null` if it is not the shape of an intent.
export function intentDoc(def: unknown): IntentDoc | null {
  const d = obj(def);
  if (!d || !Array.isArray(d.steps)) return null;
  const { label, description, options, steps, ...rest } = d;
  return {
    label: str(label),
    description: str(description),
    options: Object.entries(obj(options) ?? {}).map(([name, o]) => ({ name, label: str(obj(o)?.label), description: str(obj(o)?.description) })),
    rest,
    nodes: nodesFrom(steps as CombinationStep[], "", true),
  };
}

/// What the server is sent to save: the doc as plain data. It writes the file and checks it.
export function intentDefinition(doc: IntentDoc): Record<string, unknown> {
  const options = Object.fromEntries(doc.options.map((o) => [o.name, { label: o.label, ...(o.description ? { description: o.description } : {}) }]));
  return {
    label: doc.label,
    ...(doc.description ? { description: doc.description } : {}),
    ...doc.rest,
    ...(doc.options.length ? { options } : {}),
    steps: stepsOf(doc.nodes, true),
  };
}

/// The smallest intent that meets the rules floor: someone writes and a fresh session reviews.
export function newIntentDefinition(label: string): Record<string, unknown> {
  return {
    label,
    steps: [
      { name: "author", session: "new", task: "{task}", writes: ["."] },
      { name: "review", role: "review", session: "new", task: "Review the change against what was asked: {task}", shape: "review", writes: [".orquesta-review/review/"] },
    ],
  };
}

export function conditionOf(n: TreeNode): Condition {
  const [w, u] = [str(n.extra.when), str(n.extra.unless)];
  return w ? { kind: "when", option: w } : u ? { kind: "unless", option: u } : { kind: "always" };
}

/// `extra` with the step's inclusion set: a step is in the plan always, only with an option, or only without it.
export function withCondition(extra: Record<string, unknown>, c: Condition): Record<string, unknown> {
  const { when: _w, unless: _u, ...rest } = extra;
  return c.kind === "always" || !c.option ? rest : { ...rest, [c.kind]: c.option };
}

/// Whether the step is in the plan the person gets with the options of `view` turned on.
export function included(n: TreeNode, view: string[]): boolean {
  const [w, u] = [str(n.extra.when), str(n.extra.unless)];
  return (!w || view.includes(w)) && (!u || !view.includes(u));
}

/// The steps of the plan with `view` on, for the canvas. A chain follows the order of the list among
/// the steps that are there (that is what the engine does); a graph keeps the links between them.
export function shown(nodes: TreeNode[], view: string[]): TreeNode[] {
  const here = nodes.filter((n) => included(n, view));
  const keys = new Set(here.map((n) => n.key));
  return here.map((n, i) => (n.linear ? { ...n, deps: i ? [here[i - 1].key] : [] } : { ...n, deps: n.deps.filter((k) => keys.has(k)) }));
}

/// A chain whose steps depend on options cannot be connected by hand: each combination of options has
/// its own chain, and connecting would have to say what every one of them becomes.
export function chainLocked(nodes: TreeNode[]): boolean {
  return nodes.some((n) => n.linear) && nodes.some((n) => n.extra.when || n.extra.unless);
}

/// The steps with an option renamed where they name it.
export function renameInNodes(nodes: TreeNode[], from: string, to: string): TreeNode[] {
  const move = (v: unknown) => (v === from ? to : v);
  return nodes.map((n) => ({ ...n, extra: { ...n.extra, ...(n.extra.when != null ? { when: move(n.extra.when) } : {}), ...(n.extra.unless != null ? { unless: move(n.extra.unless) } : {}) } }));
}

/// Removing an option leaves its steps in the plan, always.
export function clearOption(nodes: TreeNode[], name: string): TreeNode[] {
  return nodes.map((n) => (n.extra.when === name || n.extra.unless === name ? { ...n, extra: withCondition(n.extra, { kind: "always" }) } : n));
}

export function renameOption(doc: IntentDoc, from: string, to: string): IntentDoc {
  return { ...doc, options: doc.options.map((o) => (o.name === from ? { ...o, name: to } : o)), nodes: renameInNodes(doc.nodes, from, to) };
}

export function removeOption(doc: IntentDoc, name: string): IntentDoc {
  return { ...doc, options: doc.options.filter((o) => o.name !== name), nodes: clearOption(doc.nodes, name) };
}

/// What is plainly wrong before asking the server (the server decides everything else): a reason, or `null`.
export function checkIntent(doc: IntentDoc): string | null {
  const m = msg().templates;
  if (!doc.label.trim()) return m.needLabel;
  const names = new Set<string>();
  for (const o of doc.options) {
    if (!validName(o.name)) return m.optionNameRule(o.name);
    if (names.has(o.name)) return m.optionRepeated(o.name);
    if (!o.label.trim()) return m.optionNeedsLabel(o.name);
    names.add(o.name);
  }
  return validate(doc.nodes, true);
}
