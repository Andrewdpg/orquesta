import { useRef, useState, type ReactNode } from "react";
import { useDismiss } from "./useDismiss";
import { useMessages } from "../i18n";

/// The «⋯» of a screen: opens a list of actions and closes when one is picked, with Escape or by clicking outside.
export function Menu({ children, text = "⋯", labelText, buttonClass = "btn" }: { children: ReactNode; text?: string; labelText?: string; buttonClass?: string }) {
  const m = useMessages().common;
  const [isOpen, setIsOpen] = useState(false);

  const root = useRef<HTMLDivElement>(null);
  useDismiss(isOpen, root, () => setIsOpen(false));

  return (
    <div className="menu" ref={root}>
      <button type="button" className={buttonClass} aria-label={labelText ?? m.moreActions} aria-haspopup="menu" aria-expanded={isOpen} onClick={() => setIsOpen(!isOpen)}>{text}</button>
      {isOpen ? (
        <div className="menu-list" role="menu" onClick={() => setIsOpen(false)}>
          {children}
        </div>
      ) : null}
    </div>
  );
}
