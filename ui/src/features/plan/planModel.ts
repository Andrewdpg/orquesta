import type {
  Harness,
  Check,
  DeclaredShape as Shape,
  CombinationStep,
  Session,
} from "../../api";
import { msg } from "../../i18n/index.ts";

export type { Shape, Session };
// ponytail: the editor's own discriminator (a step with `tarea` or with `comando`); Rust does not name it.
export type Kind = "agent" | "gate";

export type TreeNode = {
  key: string;
  kind: Kind;
  name: string;
  harness: Harness;
  model: string;
  session: Session;
  task: string;
  writes: string[];
  produces: string[];
  shape: Shape;
  approves: string;
  deps: string[];
  /** A linear plan does not write `depende_de`: the order of the list is the chain. */
  linear: boolean;
  /** Fields of the combination that the editor does not own but must not lose. */
  extra: Record<string, unknown>;
};

export function unique(xs: string[]): string[] {
  return [...new Set(xs.filter(Boolean))];
}

export function validName(n: string): boolean {
  return /^[a-z0-9][a-z0-9_-]*$/.test(n);
}

export function agent(key: string, name: string, model: string, area: string): TreeNode {
  return {
    key,
    kind: "agent",
    name,
    harness: "claude",
    model,
    session: "new",
    task: "",
    writes: area ? [area] : [],
    produces: [],
    shape: "free",
    approves: "",
    deps: [],
    linear: true,
    extra: {},
  };
}

export function approval(key: string, name: string, model: string): TreeNode {
  return { ...agent(key, name, model, ""), kind: "gate" };
}

/// The minimum plan that meets the floor: someone writes and a review in a new session looks at it.
export function defaultPlan(model: string, area: string): TreeNode[] {
  const author = { ...agent("n1", "author", model, area), linear: false };
  const review: TreeNode = {
    ...agent("n2", "review", model, ".orquesta-review/"),
    task: "Review the author's work with a fresh session.",
    shape: "review",
    deps: ["n1"],
    linear: false,
  };
  return [author, review];
}

/// The nodes of `steps`. A template's steps never name a model (the role does): with `template`, a
/// `harness` or `model` the file does have stays in `extra`, untouched, instead of becoming the node's.
export function nodesFrom(steps: CombinationStep[], model: string, template = false): TreeNode[] {
  const itemKeys = new Map<string, string>();
  steps.forEach((p, i) => itemKeys.set(p.name, `n${i + 1}`));
  const linear = !steps.some((p) => p.depends_on != null);
  return steps.map((p, i) => {
    const key = `n${i + 1}`;
    const previous = i > 0 ? itemKeys.get(steps[i - 1].name) : null;
    const deps = linear
      ? (previous ? [previous] : [])
      : (p.depends_on ?? []).map((n) => itemKeys.get(n)).filter((n): n is string => Boolean(n));
    const target = p.approves ? itemKeys.get(p.approves) : null;
    if (target && !deps.includes(target)) deps.push(target);
    const { name: _name, harness: _harness, model: _model, session: _session, task: _task, writes: _writes, produces: _produces, shape: _shape, approves: _approves, depends_on: _deps, ...rest } = p;
    const extra: Record<string, unknown> = template ? { ...rest, ...(p.harness != null ? { harness: p.harness } : {}), ...(p.model != null ? { model: p.model } : {}) } : rest;
    if (p.approves) return { ...approval(key, p.name, model), approves: target ?? "", deps, linear, extra };
    return {
      ...agent(key, p.name, template ? model : (p.model ?? model), ""),
      harness: template ? "claude" : p.harness === "agy" ? "agy" : p.harness === "opencode" ? "opencode" : "claude",
      session: p.session === "author" ? "author" : "new",
      task: p.task ?? "",
      writes: p.writes ?? [],
      produces: p.produces ?? [],
      shape: p.shape === "review" || p.shape === "answer" ? p.shape : "free",
      deps,
      linear,
      extra,
    };
  });
}

/// The nodes to adopt when the backend added steps on save, if there are no local changes.
export function sync(nodes: TreeNode[], saved: string, initialSteps: CombinationStep[] | null | undefined, model: string): TreeNode[] | null {
  if (!initialSteps?.length) return null;
  const next = nodesFrom(initialSteps, model);
  if (JSON.stringify(next) === JSON.stringify(nodes) || JSON.stringify(nodes) !== saved) return null;
  return next;
}

/// The node shaped like a plan step, to ask which fields apply to it.
export function stepOf(n: TreeNode): CombinationStep {
  return { ...(n.extra as Partial<CombinationStep>), name: n.name, approves: n.kind === "gate" ? n.approves || n.key : null, writes: n.writes };
}

export const effectiveDeps = (n: TreeNode): string[] => unique([...n.deps, n.kind === "gate" ? n.approves : ""]);

/// `nodes` with `to` coming after `from`; null if `from` already comes after `to` (it would close a loop).
export function linked(nodes: TreeNode[], from: string, to: string): TreeNode[] | null {
  const seen = new Set<string>();
  const stack = [from];
  while (stack.length) {
    const k = stack.pop() as string;
    if (k === to) return null;
    if (seen.has(k)) continue;
    seen.add(k);
    const n = nodes.find((x) => x.key === k);
    if (n) stack.push(...effectiveDeps(n));
  }
  const dest = nodes.find((x) => x.key === to);
  return dest ? withDeps(nodes, to, unique([...dest.deps, from])) : nodes;
}

/// `nodes` without `to` coming after `from`. What an approval approves cannot be cut: it is what it approves.
export function unlinked(nodes: TreeNode[], from: string, to: string): TreeNode[] {
  const dest = nodes.find((x) => x.key === to);
  if (!dest || (dest.kind === "gate" && dest.approves === from)) return nodes;
  return withDeps(nodes, to, dest.deps.filter((d) => d !== from));
}

/// The nodes by dependency level: the first column depends on no one.
export function sortItems(nodes: TreeNode[]): { con: { n: TreeNode; i: number; level: number }[]; levels: TreeNode[][] } {
  const byKeyIndex = new Map(nodes.map((n) => [n.key, n]));
  const level = new Map<string, number>();
  const calculating = new Set<string>();
  const visit = (key: string): number => {
    if (level.has(key)) return level.get(key) ?? 0;
    if (calculating.has(key)) return 0;
    calculating.add(key);
    const n = byKeyIndex.get(key);
    const v = n ? Math.max(-1, ...effectiveDeps(n).filter((k) => byKeyIndex.has(k)).map((k) => visit(k))) + 1 : 0;
    calculating.delete(key);
    level.set(key, v);
    return v;
  };
  const con = nodes.map((n, i) => ({ n, i, level: visit(n.key) }));
  con.sort((a, b) => a.level - b.level || a.i - b.i);
  const levels: TreeNode[][] = [];
  for (const x of con) {
    while (levels.length <= x.level) levels.push([]);
    levels[x.level].push(x.n);
  }
  return { con, levels };
}

/// Two steps of a template that can never be in the same plan: one is in only with an option and the other only without it.
export function exclusive(a: TreeNode, b: TreeNode): boolean {
  const [aw, au, bw, bu] = [a.extra.when, a.extra.unless, b.extra.when, b.extra.unless];
  return (typeof aw === "string" && aw === bu) || (typeof au === "string" && au === bw);
}

/// Why the node's name does not do. In a template the same name may repeat between steps that exclude
/// each other (the engine checks every combination of options when it is saved).
export function nameError(n: TreeNode, nodes: TreeNode[], template = false): string | null {
  const m = msg().plan;
  if (!validName(n.name)) return m.nameRule;
  return nodes.filter((x) => x.name === n.name && !(template && x !== n && exclusive(x, n))).length > 1 ? m.nameRepeated : null;
}

/// `nodes` with the dependencies of `key` set. A plan that came as a simple chain (no dependencies written)
/// stops being one: its chain is already in each node's `deps`, so it is kept and written explicitly.
export function withDeps(nodes: TreeNode[], key: string, deps: string[]): TreeNode[] {
  return nodes.map((n) => ({ ...n, linear: false, ...(n.key === key ? { deps } : {}) }));
}

export function verificationsOf(value: unknown): Check[] {
  return Array.isArray(value) ? (value as Check[]) : [];
}

const ready = (value: unknown): string[] => (Array.isArray(value) ? (value as string[]) : []);

export function validate(nodes: TreeNode[], template = false): string | null {
  const m = msg().plan;
  if (!nodes.length) return m.needStep;
  for (const n of nodes) {
    const e = nameError(n, nodes, template);
    if (e) return m.stepError(e);
    if (n.kind === "agent") {
      if (!n.task.trim()) return m.needTask(n.name);
      if (!template && !n.model.trim()) return m.needModel(n.name);
      if (n.produces.length && !n.writes.length) return m.needFolder(n.name);
      if (n.extra.researches === "") return m.needResearchMap(n.name);
      if ((n.extra.divergence || n.extra.map_divergence) && !ready(n.extra.divergence).length && !ready(n.extra.map_divergence).length) {
        return m.needFocuses(n.name);
      }
      for (const field of ["before", "after"] as const) {
        for (const c of verificationsOf(n.extra[field])) {
          if (!c.name.trim()) return m.checkNoName(n.name, m.checkPhase[field]);
          if (!c.command.trim()) return m.checkNoCommand(n.name, c.name);
          if (typeof c.wait === "object" && c.wait !== null && !Number.isInteger(c.wait.code)) {
            return m.checkNeedsCode(n.name, c.name);
          }
        }
      }
    } else {
      if (!n.approves) return m.approvalNeedsStep(n.name);
      const q = nodes.find((x) => x.key === n.approves);
      if (!q) return m.approvalStepGone(n.name);
      if (!q.produces.length) return m.approvalNoFiles(n.name, q.name);
    }
    for (const d of effectiveDeps(n)) {
      if (!nodes.some((x) => x.key === d)) return m.depGone(n.name);
    }
  }
  return null;
}

const empty = (v: unknown) => v === "" || v === false || v == null || (Array.isArray(v) && v.length === 0);

/// The steps as the file says them. In a template (`template`) a step names no agent or model: its role does.
export function stepsOf(nodes: TreeNode[], template = false): Record<string, unknown>[] {
  // A linear plan keeps the implicit chain: it only writes `depende_de` if someone turned it into a DAG.
  const dag = nodes.some((n) => !n.linear);
  return sortItems(nodes).con.map(({ n }) => {
    const base: Record<string, unknown> = { ...n.extra, name: n.name };
    for (const k of Object.keys(base)) if (empty(base[k])) delete base[k];
    if (n.kind === "gate") {
      base.approves = nodes.find((x) => x.key === n.approves)?.name ?? "";
      for (const k of ["harness", "model", "session", "task", "writes", "produces", "shape"]) delete base[k];
    } else {
      delete base.approves;
      if (!template) {
        base.harness = n.harness;
        base.model = n.model;
      }
      base.session = n.session;
      base.task = n.task;
      if (n.writes.length) base.writes = n.writes;
      if (n.produces.length) base.produces = n.produces;
      if (n.shape !== "free") base.shape = n.shape;
    }
    if (dag) {
      base.depends_on = effectiveDeps(n)
        .map((k) => nodes.find((x) => x.key === k)?.name)
        .filter((x): x is string => Boolean(x));
    }
    return base;
  });
}

export function serialize(nodes: TreeNode[]): string {
  return `${JSON.stringify({ steps: stepsOf(nodes) }, null, 2)}\n`;
}
