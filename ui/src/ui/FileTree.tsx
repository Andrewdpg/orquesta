import { useState } from "react";
import { bytes, fileName } from "../lib/format";
import { useMessages } from "../i18n";
import {
  visibleFiles,
  artifactGroup,
  artifactGroupLabel,
  groupOrder,
  routeInGroup,
  type VisibleFile,
} from "../features/job/artifacts";

type TreeNode = {
  name: string;
  childNodes: TreeNode[];
  file?: VisibleFile;
};

function buildTree(files: VisibleFile[], group: string): TreeNode[] {
  const root: TreeNode = { name: "", childNodes: [] };
  for (const a of files) {
    const rel = group === "plan" ? fileName(a.path) : routeInGroup(a, group);
    let current = root;
    rel.split("/").filter(Boolean).forEach((part, i, parts) => {
      let child = current.childNodes.find((h) => h.name === part);
      if (!child) {
        child = { name: part, childNodes: [] };
        current.childNodes.push(child);
      }
      if (i === parts.length - 1) child.file = a;
      current = child;
    });
  }
  const order = (n: TreeNode): TreeNode => {
    n.childNodes.sort((a, b) => Number(Boolean(a.file)) - Number(Boolean(b.file)) || a.name.localeCompare(b.name));
    n.childNodes.forEach(order);
    return n;
  };
  return order(root).childNodes;
}

function TreeBranch({ node, level, onView, selected }: { node: TreeNode; level: number; onView: (a: VisibleFile) => void; selected?: string | null }) {
  if (node.file) {
    const a = node.file;
    // Why: the indent grows with the depth, a value no fixed CSS class can hold.
    return (
      <button
        type="button"
        className={`tree-item${selected === a.path ? " on" : ""}`}
        style={{ paddingLeft: 12 + level * 14 }}
        onClick={() => onView(a)}
        title={a.path}
      >
        <span className="tree-name">{node.name}</span>
        <small>{bytes(a.bytes)}</small>
      </button>
    );
  }
  return (
    <>
      <div className="tree-folder" style={{ paddingLeft: 12 + level * 14 }}>{node.name}/</div>
      {node.childNodes.map((h) => (
        <TreeBranch key={`${node.name}/${h.name}`} node={h} level={level + 1} onView={onView} selected={selected} />
      ))}
    </>
  );
}

/// The task's files grouped by stage (plan, research, deliverables, reviews…).
const PREVIEW = 2;

/// One card per kind: the first two files and a button for the rest. «Others» (machine files) starts folded.
export function FileTree({ files, onView, selected }: { files: VisibleFile[]; onView: (a: VisibleFile) => void; selected?: string | null }) {
  const m = useMessages().job;
  const [open, setOpen] = useState<string[]>([]);
  const groups = new Map<string, VisibleFile[]>();
  for (const a of visibleFiles(files)) {
    const g = artifactGroup(a);
    groups.set(g, [...(groups.get(g) ?? []), a]);
  }
  const ordered = [...groups.entries()].sort((a, b) => groupOrder(a[0]) - groupOrder(b[0]));
  return (
    <div className="tree">
      {ordered.map(([group, ready]) => {
        const isOpen = open.includes(group) || (group !== "others" && ready.length <= PREVIEW);
        const shown = group === "others" ? 0 : PREVIEW;
        return (
          <section key={group} className="tree-card">
            <div className="k tree-group">{artifactGroupLabel(group)} · {ready.length}</div>
            {isOpen
              ? buildTree(ready, group).map((n) => <TreeBranch key={n.name} node={n} level={0} onView={onView} selected={selected} />)
              : ready.slice(0, shown).map((a) => <TreeBranch key={a.path} node={{ name: fileName(a.path), childNodes: [], file: a }} level={0} onView={onView} selected={selected} />)}
            {!isOpen || open.includes(group) ? (
              <button type="button" className="tree-more" onClick={() => setOpen(isOpen ? open.filter((x) => x !== group) : [...open, group])}>
                {isOpen ? m.fewerFiles : m.moreFiles(ready.length - shown)}
              </button>
            ) : null}
          </section>
        );
      })}
    </div>
  );
}
