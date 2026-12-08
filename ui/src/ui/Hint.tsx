import { useMessages } from "../i18n";

/// A «?» that explains a terse option: shown on hover and on keyboard focus, readable by screen readers.
export function Hint({ text }: { text: string }) {
  const m = useMessages().common;
  return (
    <span className="hint" tabIndex={0} aria-label={`${m.moreInfo}: ${text}`}>
      ?
      <span className="hint-tip" role="tooltip">{text}</span>
    </span>
  );
}
