import { useRef, type ReactNode } from "react";
import { useDismiss } from "./useDismiss";

/// A panel that slides in from the right over the page, for what is read and then left: the exact prompt, a trail.
/// It closes with Escape, with the ×, or by pressing outside it; the page behind keeps its place.
export function Drawer({ title, closeLabel, onClose, children }: { title: string; closeLabel: string; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLElement>(null);
  useDismiss(true, ref, onClose);
  return (
    <>
      <div className="drawer-scrim" aria-hidden="true" />
      <aside ref={ref} className="drawer" role="dialog" aria-modal="true" aria-label={title}>
        <header className="drawer-head">
          <h2>{title}</h2>
          <button type="button" className="close" aria-label={closeLabel} onClick={onClose}>×</button>
        </header>
        <div className="drawer-body">{children}</div>
      </aside>
    </>
  );
}
