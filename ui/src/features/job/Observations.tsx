import type { Observation } from "../../api";
import { useMessages } from "../../i18n";

/// The findings that stayed open when the job was approved: approving does not forget them.
export function Observations({ items }: { items: Observation[] }) {
  const m = useMessages().job.observations;
  if (!items.length) return null;
  return (
    <div className="notice-line" role="status">
      <p>{m.title(items.length)}</p>
      <ul>
        {items.map((o) => (
          <li key={o.number}>
            <strong>{o.title}</strong>
            {o.files?.length ? <code> {o.files.join(", ")}</code> : null}
          </li>
        ))}
      </ul>
    </div>
  );
}
