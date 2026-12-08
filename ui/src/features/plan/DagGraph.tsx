import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointer } from "react";
import { capPoints, type Point } from "../job/points";
import { useMessages } from "../../i18n";
import { centerOn, fit, visible, zoomAt, type Rect, type Size, type View } from "./viewport";

export type Visual = "done" | "running" | "pending" | "wait" | "broken";

export interface TreeNode {
  itemKey: string;
  index: number;
  title: string;
  sub: string;
  visual: Visual;
  gate: boolean;
  points: Point[];
  /** The reason for the growth this step added, for the node title. */
  whyText?: string | null;
  /** A small line above the title (the journey says which kind of job it is). */
  kind?: string;
  /** A placeholder node: dashed, with only its title, where something could be added. */
  placeholder?: boolean;
}

/// How an edge looks is the state of the node it leaves: done (solid green), running or waiting (dashed accent), the rest (dashed gray).
type Edge = { itemKey: string; origin: string; destination: string; d: string; kind: "done" | "live" | "idle" };

function edgeKind(v: Visual | undefined): Edge["kind"] {
  return v === "done" ? "done" : v === "running" || v === "wait" ? "live" : "idle";
}

/// The first view never shrinks the nodes below this: text stays readable, the rest is panned.
const READABLE_K = 0.8;
const MINIMAP: Size = { w: 190, h: 90 };

/// The graph canvas, shared by the run (read) and the plan editor: an infinite surface where
/// the waves are columns left to right. Drag the background to pan, ctrl/cmd + wheel or the
/// buttons to zoom. The edges are measured from the DOM in world coordinates, so they follow
/// any layout the CSS produces.
export function Canvas({
  nodes,
  waves,
  dependencies,
  selected,
  onSelect,
  legend = true,
  questions = {},
  minimap = true,
  connect,
}: {
  nodes: TreeNode[];
  waves: string[][];
  dependencies: Record<string, string[]>;
  selected: number | null;
  onSelect: (index: number) => void;
  /** The legend counts the run's state; a plan being edited has none. */
  legend?: boolean;
  /** How many questions were born in each node and how many are still open. */
  questions?: Record<number, { openCount: number; total: number }>;
  /** The journey page has none: its graph is small. */
  minimap?: boolean;
  /** The plan editor: drag from a node's dot to another node to link them; click a link to cut it. */
  connect?: { onLink: (from: string, to: string) => void; onUnlink: (from: string, to: string) => void; canUnlink?: (from: string, to: string) => boolean };
}) {
  const m = useMessages().plan;
  const boxRef = useRef<HTMLDivElement | null>(null);
  const worldRef = useRef<HTMLDivElement | null>(null);
  const nodesRef = useRef<Map<string, HTMLElement>>(new Map());
  const [edges, setEdges] = useState<Edge[]>([]);
  const [rects, setRects] = useState<Record<string, Rect>>({});
  const [world, setWorld] = useState<Size>({ w: 0, h: 0 });
  const [box, setBox] = useState<Size>({ w: 0, h: 0 });
  const [view, setView] = useState<View>({ x: 0, y: 0, k: 1 });
  const viewRef = useRef(view);
  viewRef.current = view;
  // Until the person moves the view, every measure re-frames the graph (the side panel opening changes the box).
  const touched = useRef(false);
  const drag = useRef<{ x: number; y: number } | null>(null);
  const [panning, setPanning] = useState(false);
  // A link being dragged: where it leaves from and where the cursor is, in world coordinates.
  const [pulling, setPulling] = useState<{ from: string; x: number; y: number } | null>(null);
  const byKey = new Map(nodes.map((n) => [n.itemKey, n] as const));
  // Edges are recalculated when the graph's shape or a node's measurements change, not on every read.
  const signature = JSON.stringify([waves, dependencies, nodes.map((n) => [n.visual, n.points.length, n.sub])]);

  useLayoutEffect(() => {
    const boxEl = boxRef.current;
    const worldEl = worldRef.current;
    if (!boxEl || !worldEl) return;
    const measure = () => {
      const k = viewRef.current.k;
      const w = worldEl.getBoundingClientRect();
      const b = boxEl.getBoundingClientRect();
      const r: Record<string, Rect> = {};
      for (const [key, el] of nodesRef.current) {
        const e = el.getBoundingClientRect();
        r[key] = { x: (e.left - w.left) / k, y: (e.top - w.top) / k, w: e.width / k, h: e.height / k };
      }
      const newOnes: Edge[] = [];
      for (const [destination, deps] of Object.entries(dependencies)) {
        const d = r[destination];
        if (!d) continue;
        for (const origin of deps) {
          const o = r[origin];
          if (!o) continue;
          const x1 = o.x + o.w, y1 = o.y + o.h / 2, x2 = d.x, y2 = d.y + d.h / 2;
          const c = Math.max(16, (x2 - x1) / 2);
          newOnes.push({
            itemKey: `${origin}->${destination}`,
            origin,
            destination,
            d: `M ${x1} ${y1} C ${x1 + c} ${y1}, ${x2 - c} ${y2}, ${x2} ${y2}`,
            kind: edgeKind(byKey.get(origin)?.visual),
          });
        }
      }
      const content = { w: w.width / k, h: w.height / k };
      const size = { w: b.width, h: b.height };
      setRects(r);
      setEdges(newOnes);
      setWorld(content);
      setBox(size);
      if (!touched.current && content.w && size.w) setView(fit(content, size, 32, READABLE_K));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(boxEl);
    ro.observe(worldEl);
    return () => ro.disconnect();
  }, [signature]);

  // Ctrl/cmd + wheel zooms toward the cursor; a plain wheel keeps scrolling the page.
  useEffect(() => {
    const el = boxRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      touched.current = true;
      const b = el.getBoundingClientRect();
      setView((v) => zoomAt(v, Math.exp(-e.deltaY * 0.0015), e.clientX - b.left, e.clientY - b.top));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const down = (e: ReactPointer<HTMLDivElement>) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest(".node, .canvas-ui, .edge-hit")) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY };
    touched.current = true;
    setPanning(true);
  };
  const move = (e: ReactPointer<HTMLDivElement>) => {
    const from = drag.current;
    if (!from) return;
    drag.current = { x: e.clientX, y: e.clientY };
    setView((v) => ({ ...v, x: v.x + e.clientX - from.x, y: v.y + e.clientY - from.y }));
  };
  const up = () => {
    drag.current = null;
    setPanning(false);
  };
  // Why: pointer shortcut; the keyboard route is the 'comes after' checklist in NodeInspector/JourneyEditor (same deps write).
  // Journey jobs have no approval gates, so JourneyEditor needs no canUnlink.
  const pull = (e: ReactPointer<HTMLElement>, from: string) => {
    if (e.button !== 0 || !connect) return;
    e.stopPropagation();
    e.preventDefault();
    const world = worldRef.current;
    if (!world) return;
    const at = (ev: PointerEvent) => {
      const w = world.getBoundingClientRect();
      const k = viewRef.current.k;
      return { x: (ev.clientX - w.left) / k, y: (ev.clientY - w.top) / k };
    };
    setPulling({ from, ...at(e.nativeEvent) });
    const moveIt = (ev: PointerEvent) => setPulling({ from, ...at(ev) });
    const end = (ev: PointerEvent) => {
      window.removeEventListener("pointermove", moveIt);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      const to = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-node]")?.dataset.node;
      setPulling(null);
      if (ev.type === "pointerup" && to && to !== from) connect.onLink(from, to);
    };
    window.addEventListener("pointermove", moveIt);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
  };
  const zoomBy = (f: number) => {
    touched.current = true;
    setView((v) => zoomAt(v, f, box.w / 2, box.h / 2));
  };
  const frame = () => {
    touched.current = false;
    setView(fit(world, box));
  };

  // Picking a node that is out of sight brings it to the middle (the panel opening can cover the last one).
  const pickedKey = selected == null ? undefined : nodes.find((n) => n.index === selected)?.itemKey;
  useEffect(() => {
    const r = pickedKey ? rects[pickedKey] : undefined;
    if (!r || !box.w) return;
    const v = visible(view, box);
    const inside = r.x >= v.x && r.y >= v.y && r.x + r.w <= v.x + v.w && r.y + r.h <= v.y + v.h;
    if (!inside) {
      touched.current = true;
      setView(centerOn(view, r.x + r.w / 2, r.y + r.h / 2, box));
    }
    // Why: `view` and `rects` are left out on purpose: the effect re-centres only when the picked node changes or
    // appears, not on every pan, zoom or re-measure.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pickedKey, box.w, pickedKey ? rects[pickedKey] !== undefined : false]);

  const hasBroken = nodes.some((n) => n.visual === "broken");
  // The minimap frames the graph together with what the box shows, so the viewport outline always fits.
  const seen = visible(view, box);
  const left = Math.min(0, seen.x), top = Math.min(0, seen.y);
  const right = Math.max(world.w, seen.x + seen.w), bottom = Math.max(world.h, seen.y + seen.h);
  const scale = Math.min(MINIMAP.w / ((right - left) || 1), MINIMAP.h / ((bottom - top) || 1));

  return (
    <div className="canvas">
      <div
        className={`canvas-view${panning ? " panning" : ""}`}
        ref={boxRef}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={up}
      >
        {/* Why: the pan and zoom are per-frame values, so they are set inline. */}
        <div className="canvas-world" ref={worldRef} style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.k})` }}>
          <svg className="canvas-edges" aria-hidden="true">
            {edges.map((a) => (
              <g key={a.itemKey} className="edge">
                <path d={a.d} className={a.kind} />
                {connect && (connect.canUnlink?.(a.origin, a.destination) ?? true) ? (
                  <path d={a.d} className="edge-hit" onClick={() => connect.onUnlink(a.origin, a.destination)}>
                    <title>{m.cutLink}</title>
                  </path>
                ) : null}
              </g>
            ))}
            {pulling && rects[pulling.from] ? (
              <path
                className="pulling"
                d={`M ${rects[pulling.from].x + rects[pulling.from].w} ${rects[pulling.from].y + rects[pulling.from].h / 2} L ${pulling.x} ${pulling.y}`}
              />
            ) : null}
          </svg>
          {waves.map((wave, i) => (
            <div className={`wave${wave.length > 1 ? " parallel" : ""}`} key={i}>
              {wave.length > 1 ? <span className="wave-label">{m.parallel}</span> : null}
              {wave.map((itemKey) => {
                const n = byKey.get(itemKey);
                if (!n) return null;
                const finished = n.points.filter((p) => p === "done").length;
                const { viewing, more } = capPoints(n.points);
                return (
                  <button
                    key={itemKey}
                    type="button"
                    ref={(el) => {
                      if (el) nodesRef.current.set(itemKey, el);
                      else nodesRef.current.delete(itemKey);
                    }}
                    data-node={itemKey}
                    className={`node ${n.visual}${n.gate ? " gate" : ""}${n.placeholder ? " placeholder" : ""}${selected === n.index ? " picked" : ""}`}
                    aria-pressed={selected === n.index}
                    title={n.whyText ?? undefined}
                    onClick={() => onSelect(n.index)}
                  >
                    {n.kind ? <small className="node-kind">{n.kind}</small> : null}
                    <b>
                      {n.gate ? "◆ " : n.visual === "done" ? <span className="tick">✓ </span> : null}
                    {n.title}
                    </b>
                    <small>{n.sub}</small>
                    {questions[n.index]?.openCount ? (
                      <span className="node-questions open-ones" title={m.openQuestions(questions[n.index].openCount)}>
                        {`? ${questions[n.index].openCount}`}
                      </span>
                    ) : null}
                    {n.points.length ? (
                      <span className="points" role="img" aria-label={m.subagentsDone(finished, n.points.length)}>
                        {viewing.map((p, j) => (
                          <i key={j} className={p} />
                        ))}
                        {more ? <em>+{more}</em> : null}
                      </span>
                    ) : null}
                    {connect ? (
                      <span
                        className={`handle${pulling?.from === itemKey ? " pulling" : ""}`}
                        role="presentation"
                        title={m.dragToLink}
                        onPointerDown={(e) => pull(e, itemKey)}
                        onClick={(e) => e.stopPropagation()}
                      />
                    ) : null}
                  </button>
                );
              })}
            </div>
          ))}
        </div>
        <div className="canvas-ui canvas-controls">
          <button type="button" aria-label={m.zoomOut} onClick={() => zoomBy(0.8)}>−</button>
          <span className="zoom-level">{Math.round(view.k * 100)}%</span>
          <button type="button" aria-label={m.zoomIn} onClick={() => zoomBy(1.25)}>+</button>
          <button type="button" className="fit" aria-label={m.fitView} onClick={frame}>{m.fitShort}</button>
        </div>
        {minimap && world.w && box.w ? (
          <svg
            className="canvas-ui canvas-minimap"
            width={MINIMAP.w}
            height={MINIMAP.h}
            role="img"
            aria-label={m.minimap}
            onClick={(e) => {
              const b = e.currentTarget.getBoundingClientRect();
              touched.current = true;
              setView((v) => centerOn(v, (e.clientX - b.left) / scale + left, (e.clientY - b.top) / scale + top, box));
            }}
          >
            {Object.entries(rects).map(([key, r]) => (
              <rect key={key} x={(r.x - left) * scale} y={(r.y - top) * scale} width={r.w * scale} height={r.h * scale} rx={2} className={byKey.get(key)?.visual} />
            ))}
            <rect className="viewport" x={(seen.x - left) * scale} y={(seen.y - top) * scale} width={seen.w * scale} height={seen.h * scale} />
          </svg>
        ) : null}
      </div>
      <p className="canvas-hint canvas-ui" aria-hidden="true">{m.canvasHint}</p>
      {legend ? (
        <div className="legend" aria-hidden="true">
          <span><i className="done" /> {m.legendDone}</span>
          <span><i className="running" /> {m.legendRunning}</span>
          <span><i className="queue" /> {m.legendPending}</span>
          <span>◆ {m.legendWaits}</span>
          {hasBroken ? <span className="broken"><i className="broken" /> {m.legendStopped}</span> : null}
        </div>
      ) : null}
    </div>
  );
}
