import type { FindingView } from "../../api";
import { useMessages } from "../../i18n";

/// What an area found, next to its row: each finding with the quote and where it comes from, so the
/// person does not have to open `findings.md` to see it. A person is named for the role they spoke in. `compact` leaves the quote out (it stays in the tooltip and in the findings file).
export function AreaFindingsList({ findings, compact = false }: { findings: FindingView[]; compact?: boolean }) {
  const t = useMessages().plan.mapEditor;
  if (!findings.length) return null;
  return (
    <ul className={compact ? "area-findings compact" : "area-findings"} aria-label={t.findings(findings.length)}>
      {findings.map((f) => (
        <li key={f.number} title={f.quote ?? undefined}>
          <b>{f.title}</b>
          {f.quote && !compact ? <q>{f.quote}</q> : null}
          <small>{t.source(f.kind, f.source)}</small>
        </li>
      ))}
    </ul>
  );
}
