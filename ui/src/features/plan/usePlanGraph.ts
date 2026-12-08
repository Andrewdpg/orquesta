import { errorText } from "../../lib/format";
import { useEffect, useMemo, useRef, useState } from "react";
import { fetchProjectFiles, type ModelAudit, type Project } from "../../api";
import { humanModel } from "../job/voice";
import type { TreeNode as CanvasNode } from "./DagGraph";
import { useMessages } from "../../i18n";
import type { Messages } from "../../i18n/types";
import { agent, approval, effectiveDeps, linked, nameError, sortItems, unique, unlinked, withDeps, type TreeNode } from "./planModel";

/// What the canvas draws for `nodes`: one card each, the columns by dependency, and who each depends on.
/// A template draws the same, with its own words under the name (`sub`) and the repeats it allows.
export function graphOf(nodes: TreeNode[], m: Messages["plan"], opts: { template?: boolean; sub?: (n: TreeNode) => string; confirms?: (n: TreeNode) => boolean } = {}) {
  const byKeyIndex = new Map(nodes.map((n) => [n.key, n]));
  const { con, levels } = sortItems(nodes);
  const waves = levels.map((col) => col.map((n) => n.key));
  const dependencies: Record<string, string[]> = {};
  for (const n of nodes) dependencies[n.key] = effectiveDeps(n).filter((k) => byKeyIndex.has(k));
  const items: CanvasNode[] = con.map(({ n, i }) => {
    const e = nameError(n, nodes, opts.template);
    const sub = e ? e : n.kind === "gate" ? m.yourApproval : (opts.sub?.(n) ?? [n.harness, humanModel(n.model), n.writes.length ? null : m.readsOnly, opts.confirms?.(n) ? m.asksConfirmation : null].filter(Boolean).join(" · "));
    return {
      itemKey: n.key,
      index: i,
      title: n.name || m.unnamed,
      sub,
      visual: e ? "broken" : n.kind === "gate" ? "wait" : "pending",
      gate: n.kind === "gate",
      points: [],
    };
  });
  return { items, waves, dependencies };
}

export type Files = { options: string[]; loading: boolean; truncated: boolean; error: string | null };

/// What editing a graph of steps is, apart from where it is shown and how it is saved: the nodes, the
/// selected one, connecting two, the project's files for the paths, and what the canvas draws. The plan
/// editor and the template editor are two skins over this.
export function usePlanGraph({
  project,
  model,
  base,
  initial,
  audit,
}: {
  project: Project;
  model: string;
  base: string;
  initial: () => TreeNode[];
  /** The plan's model audit: which steps ask for the person's confirmation. */
  audit?: ModelAudit | null;
}) {
  const m = useMessages().plan;
  const [nodes, setNodes] = useState<TreeNode[]>(initial);
  const [saved, setSaved] = useState(() => JSON.stringify(nodes));
  const [selected, setSelected] = useState("");
  const [connecting, setConnecting] = useState<string | null>(null);
  const seq = useRef(nodes.length);

  const [files, setFiles] = useState<Files>({ options: [], loading: true, truncated: false, error: null });
  useEffect(() => {
    let isAlive = true;
    fetchProjectFiles(project.id)
      .then((r) => isAlive && setFiles({ options: r.files, loading: false, truncated: r.truncated, error: null }))
      .catch((e) => isAlive && setFiles({ options: [], loading: false, truncated: false, error: errorText(e) }));
    return () => {
      isAlive = false;
    };
  }, [project.id]);

  const dirty = JSON.stringify(nodes) !== saved;
  const nextKey = () => {
    seq.current += 1;
    return `n${seq.current}`;
  };
  const freeName = (prefix: string) => {
    let k = 1;
    while (nodes.some((n) => n.name === `${prefix}-${k}`)) k += 1;
    return `${prefix}-${k}`;
  };

  const addAgent = () => {
    const k = nextKey();
    setNodes((ns) => [...ns, agent(k, freeName("step"), model, base)]);
    setSelected(k);
    setConnecting(null);
  };
  const addApproval = () => {
    const k = nextKey();
    setNodes((ns) => [...ns, approval(k, freeName("approval"), model)]);
    setSelected(k);
    setConnecting(null);
  };
  const applyChange = (key: string, patch: Partial<TreeNode>) => {
    setNodes((ns) => {
      const { deps, ...rest } = patch;
      const next = deps ? withDeps(ns, key, deps) : ns;
      return next.map((n) => (n.key === key ? { ...n, ...rest } : n));
    });
  };
  const erase = (key: string) => {
    setNodes((ns) => ns.filter((n) => n.key !== key).map((n) => ({ ...n, deps: n.deps.filter((d) => d !== key), approves: n.approves === key ? "" : n.approves })));
    if (selected === key) setSelected("");
    if (connecting === key) setConnecting(null);
  };
  /// A drag from one node to another on the canvas: `to` comes after `from`, unless that closes a loop.
  const link = (from: string, to: string) => setNodes((ns) => linked(ns, from, to) ?? ns);
  const unlink = (from: string, to: string) => setNodes((ns) => unlinked(ns, from, to));
  /// A click on the node at `i` of what the canvas shows (the nodes, unless the editor draws a part of
  /// them): it joins the one being connected, or it is selected.
  const choose = (i: number, shown: TreeNode[] = nodes) => {
    const n = shown[i];
    if (!n) return;
    if (connecting) {
      if (connecting !== n.key) applyChange(n.key, { deps: unique([...n.deps, connecting]) });
      setConnecting(null);
      return;
    }
    setSelected(n.key);
  };

  const graph = useMemo(() => graphOf(nodes, m, { confirms: (n) => Boolean(audit?.steps?.[n.name]?.requires_confirmation) }), [nodes, m, audit]);

  return { nodes, setNodes, saved, setSaved, selected, setSelected, connecting, setConnecting, files, dirty, addAgent, addApproval, applyChange, erase, choose, link, unlink, graph };
}
