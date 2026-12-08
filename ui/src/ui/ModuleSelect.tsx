import { useState } from "react";
import { useMessages } from "../i18n";

const NEW = "\u0000nuevo";

/// The same module selector in the create box and in the task header: an existing one or a new one.
export function ModuleSelect({
  modules,
  value,
  onChanged,
  onCommit,
  disabled = false,
}: {
  modules: string[];
  value: string;
  onChanged: (value: string) => void;
  /** Called when the choice is made: when picking an existing one or when leaving the new module. */
  onCommit?: (value: string) => void;
  disabled?: boolean;
}) {
  const m = useMessages().common;
  const [newValue, setNew] = useState(false);
  const finish = () => {
    const cleaned = value.trim();
    if (!cleaned) setNew(false);
    onCommit?.(cleaned);
  };
  return (
    <label className="chip module-chip">
      <span className="pt" />
      {newValue ? (
        <input
          value={value}
          onChange={(e) => onChanged(e.target.value)}
          onBlur={finish}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              e.currentTarget.blur();
            }
          }}
          placeholder={m.moduleName}
          aria-label={m.newModuleLabel}
          autoFocus
          disabled={disabled}
        />
      ) : (
        <select
          value={value}
          onChange={(e) => {
            if (e.target.value === NEW) {
              onChanged("");
              setNew(true);
              return;
            }
            onChanged(e.target.value);
            onCommit?.(e.target.value);
          }}
          aria-label={m.moduleLabel}
          disabled={disabled}
        >
          <option value="">{m.noModule}</option>
          {modules.map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
          <option value={NEW}>{m.newModule}</option>
        </select>
      )}
    </label>
  );
}
