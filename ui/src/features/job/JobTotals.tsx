/// The job's numbers, each once: label above value.
export function JobTotals({ items }: { items: { label: string; value: string; note?: string }[] }) {
  return (
    <dl className="job-totals">
      {items.map((t) => (
        <div key={t.label}>
          <dt>{t.label}</dt>
          <dd>{t.value}{t.note ? <small> {t.note}</small> : null}</dd>
        </div>
      ))}
    </dl>
  );
}
