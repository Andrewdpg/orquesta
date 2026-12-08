import { useEffect, useRef, useState } from "react";
import { useMessages } from "../i18n";

export function PathPicker({
  label,
  valuesList,
  options,
  onChange,
  loading = false,
  truncated = false,
  error,
  placeholder,
  disabled = false,
}: {
  label: string;
  valuesList: string[];
  options: string[];
  onChange: (routes: string[]) => void;
  loading?: boolean;
  truncated?: boolean;
  error?: string | null;
  placeholder?: string;
  disabled?: boolean;
}) {
  const m = useMessages().common;
  const [isOpen, setIsOpen] = useState(false);
  const [filterValue, setFilter] = useState("");
  const [manual, setManual] = useState("");
  const root = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const outside = (e: MouseEvent) => {
      if (root.current && !root.current.contains(e.target as Node)) setIsOpen(false);
    };
    document.addEventListener("mousedown", outside);
    return () => document.removeEventListener("mousedown", outside);
  }, []);

  const available = options
    .filter((p) => !valuesList.includes(p))
    .filter((p) => p.toLowerCase().includes(filterValue.trim().toLowerCase()))
    .slice(0, 60);

  function addItem(path: string) {
    const isClean = path.trim().replace(/^\.\//, "");
    if (!isClean || valuesList.includes(isClean)) return;
    onChange([...valuesList, isClean]);
    setFilter("");
    setManual("");
  }

  function remove(path: string) {
    onChange(valuesList.filter((v) => v !== path));
  }

  return (
    <div className="field path-field" ref={root}>
      <span>{label}</span>
      <div className="path-chips">
        {valuesList.map((v) => (
          <span className="path-chip" key={v}>
            <span title={v}>{v}</span>
            <button type="button" onClick={() => remove(v)} aria-label={m.removePath(v)} disabled={disabled}>×</button>
          </span>
        ))}
        <button type="button" className="path-add" onClick={() => setIsOpen((a) => !a)} aria-expanded={isOpen} disabled={disabled}>
          {m.addPath}
        </button>
      </div>

      {isOpen && !disabled ? (
        <div className="path-menu">
          <input
            autoFocus
            value={filterValue}
            onChange={(e) => setFilter(e.target.value)}
            placeholder={placeholder ?? m.searchFileOrFolder}
            aria-label={m.searchFileOrFolder}
            onKeyDown={(e) => {
              if (e.key === "Escape") setIsOpen(false);
            }}
          />
          <div className="path-list">
            {loading ? <span className="path-empty">{m.readingFiles}</span> : null}
            {error ? <span className="path-empty">{error}</span> : null}
            {!loading && !error && !available.length ? <span className="path-empty">{m.noMatches}</span> : null}
            {available.map((p) => (
              <button type="button" className="path-option" key={p} onClick={() => addItem(p)}>
                <span className={p.endsWith("/") ? "path-dir" : "path-file"}>{p.endsWith("/") ? "▸" : "·"}</span>
                {p}
              </button>
            ))}
          </div>
          {truncated ? <span className="path-note">{m.partialList}</span> : null}
          <form
            className="path-manual"
            onSubmit={(e) => {
              e.preventDefault();
              addItem(manual);
            }}
          >
            <input value={manual} onChange={(e) => setManual(e.target.value)} placeholder={m.otherPathPlaceholder} aria-label={m.otherPath} />
            <button type="submit" className="button" disabled={!manual.trim()}>{m.add}</button>
          </form>
        </div>
      ) : null}
    </div>
  );
}
