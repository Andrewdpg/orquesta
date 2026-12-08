import { errorText } from "../lib/format";
import { useEffect, useMemo, useState } from "react";
import { fetchModels } from "../api";
import { useMessages } from "../i18n";

const cache = new Map<string, Promise<string[]>>();

function modelsOf(harness: "claude" | "opencode" | "agy"): Promise<string[]> {
  let p = cache.get(harness);
  if (!p) {
    p = fetchModels(harness).then((r) => r.models);
    cache.set(harness, p);
    p.catch(() => cache.delete(harness));
  }
  return p;
}

export function ModelSelect({
  harness,
  value,
  onChange,
  disabled = false,
  ariaLabel,
}: {
  /** Without a harness, the selector shows the catalogs and the backend infers the harness from the prefix. */
  harness?: "claude" | "opencode" | "agy";
  value: string;
  onChange: (model: string) => void;
  disabled?: boolean;
  ariaLabel?: string;
}) {
  const m = useMessages().common;
  const [models, setModels] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let isAlive = true;
    setLoading(true);
    setError(null);
    const ready = harness
      ? modelsOf(harness)
      : Promise.all([modelsOf("claude"), modelsOf("opencode"), modelsOf("agy")]).then(
          ([claude, opencode, agy]) => [...new Set([...claude, ...opencode, ...agy])],
        );
    ready
      .then((models) => {
        if (isAlive) setModels(models);
      })
      .catch((e) => {
        if (isAlive) setError(errorText(e));
      })
      .finally(() => {
        if (isAlive) setLoading(false);
      });
    return () => {
      isAlive = false;
    };
  }, [harness]);

  const groups = useMemo(() => {
    const out = new Map<string, string[]>();
    for (const m of models) {
      const i = m.indexOf("/");
      const group = i === -1 ? "claude" : m.slice(0, i);
      out.set(group, [...(out.get(group) ?? []), m]);
    }
    return [...out.entries()].sort(([a], [b]) => a.localeCompare(b));
  }, [models]);

  const missing = Boolean(value) && !models.includes(value);

  return (
    <>
      <select
        className="model-select"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        disabled={disabled || loading}
        aria-label={ariaLabel ?? m.model}
        title={error ?? undefined}
      >
        {!value ? <option value="">{loading ? m.readingModels : m.pickModel}</option> : null}
        {missing ? <option value={value}>{m.currentModel(value)}</option> : null}
        {groups.map(([group, items]) => (
          <optgroup key={group} label={group}>
            {items.map((m) => (
              <option key={m} value={m}>{m}</option>
            ))}
          </optgroup>
        ))}
      </select>
      {missing && !loading ? <small className="model-error">{m.modelMissing}</small> : null}
      {error ? <small className="model-error">{error}</small> : null}
    </>
  );
}
