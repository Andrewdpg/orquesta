import { useMessages } from "../i18n";

export function Orbit() {
  return (
    <svg className="orbit" viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="2.6" fill="currentColor" />
      <ellipse cx="12" cy="12" rx="10" ry="4" fill="none" stroke="currentColor" strokeWidth="1.2" transform="rotate(-28 12 12)" />
    </svg>
  );
}

export function ErrorPanel({ error, onRetry }: { error: string; onRetry?: () => void }) {
  const m = useMessages().common;
  return (
    <div className="error-panel">
      <span className="eyebrow">{m.cannotReadWorkspace}</span>
      <h2>{error}</h2>
      <p>{m.checkManifest}</p>
      {onRetry ? (
        <button type="button" className="button" onClick={onRetry}>
          {m.retry}
        </button>
      ) : null}
    </div>
  );
}
