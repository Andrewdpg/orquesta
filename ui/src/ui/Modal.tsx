import { useEffect, useId, useRef, type ReactNode } from "react";
import { useDismiss } from "./useDismiss";

/// A dialog over a dimmed page. It closes with Escape, the ×, or a press outside it (the shared `useDismiss`).
/// `pinned` holds it open (work in flight, or a dialog opened on top of it that handles its own dismissal).
/// Without `closeLabel` there is no ×.
export function Modal({
  title,
  eyebrow,
  hint,
  closeLabel,
  pinned = false,
  className = "",
  onClose,
  children,
}: {
  title: string;
  eyebrow?: string;
  hint?: string;
  closeLabel?: string;
  pinned?: boolean;
  className?: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useDismiss(true, ref, () => {
    if (!pinned) onClose();
  });
  // Focus moves into the dialog unless a field already took it (autoFocus).
  useEffect(() => {
    if (ref.current && !ref.current.contains(document.activeElement)) ref.current.focus();
  }, []);
  return (
    <div className="modal-backdrop">
      <div ref={ref} tabIndex={-1} className={`modal-panel ${className}`.trim()} role="dialog" aria-modal="true" aria-labelledby={titleId}>
        <div className="modal-head">
          <div>
            {eyebrow ? <span className="eyebrow">{eyebrow}</span> : null}
            <h2 id={titleId}>{title}</h2>
            {hint ? <p>{hint}</p> : null}
          </div>
          {closeLabel ? (
            <button type="button" className="icon-btn" onClick={onClose} disabled={pinned} aria-label={closeLabel}>×</button>
          ) : null}
        </div>
        {children}
      </div>
    </div>
  );
}
