import type { ReactNode } from "react";
import { useMessages } from "../../i18n";

/// The shape both template editors share: a bar with the name and actions, «About the template» on the
/// left, the canvas in the middle, the picked step or job on the right (only while one is picked) and a
/// status bar at the bottom that says whether it can be saved.
export function TemplateFrame({
  title,
  badge,
  status,
  actions,
  about,
  children,
  side,
  sideLabel,
  sideTitle,
  onCloseSide,
  footer,
  onBack,
  style,
}: {
  title: string;
  badge: string;
  status: string;
  actions: ReactNode;
  about: ReactNode;
  children: ReactNode;
  side: ReactNode;
  sideLabel: string;
  sideTitle: string;
  onCloseSide: () => void;
  footer: { kind: "error" | "ok"; text: ReactNode; goTo?: () => void } | null;
  onBack: () => void;
  style?: React.CSSProperties;
}) {
  const m = useMessages();
  const t = m.templates;
  return (
    <div className={`job-screen tpl-editor${side ? " with-side" : ""}`} style={style}>
      <header className="tpl-bar">
        <button type="button" className="tpl-back" onClick={onBack}>{t.back}</button>
        <span className="tpl-sep">/</span>
        <h1>{title}</h1>
        <span className="tpl-badge">{badge}</span>
        {status ? <span className="tpl-status">{status}</span> : null}
        <div className="act">{actions}</div>
      </header>
      <aside className="panel tpl-about" aria-label={t.aboutTemplate}>{about}</aside>
      <div className="tpl-canvas">{children}</div>
      {side ? (
        <aside className="panel tpl-side" aria-label={sideLabel}>
          <div className="tpl-side-head">
            <span className="eyebrow">{sideTitle}</span>
            <button type="button" className="close" aria-label={m.plan.closePanel} onClick={onCloseSide}>×</button>
          </div>
          {side}
        </aside>
      ) : null}
      {footer ? (
        <footer className={`tpl-foot ${footer.kind}`} role="status">
          <div>{footer.text}</div>
          {footer.goTo ? <button type="button" onClick={footer.goTo}>{t.goToStep}</button> : null}
        </footer>
      ) : null}
    </div>
  );
}
