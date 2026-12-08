import { useEffect, useRef, type RefObject } from "react";

/// Whether an event closes an open overlay: Escape, or a press outside it.
export function isDismissal(e: { type: string; key?: string; target: unknown }, inside: (target: unknown) => boolean): boolean {
  return e.type === "keydown" ? e.key === "Escape" : !inside(e.target);
}

/// Closes an open overlay on Escape or a press outside `ref`; Escape also returns focus to what had it before the overlay opened.
export function useDismiss(open: boolean, ref: RefObject<HTMLElement | null>, onClose: () => void): void {
  // The latest callback, so a new closure on each render does not re-run the effect (and lose the focus it remembers).
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (!open) return;
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const handle = (e: Event) => {
      if (!isDismissal({ type: e.type, key: (e as KeyboardEvent).key, target: e.target }, (t) => ref.current?.contains(t as Node) ?? false)) return;
      close.current();
      if (e.type === "keydown") before?.focus();
    };
    window.addEventListener("keydown", handle);
    window.addEventListener("mousedown", handle);
    return () => {
      window.removeEventListener("keydown", handle);
      window.removeEventListener("mousedown", handle);
    };
  }, [open, ref]);
}
