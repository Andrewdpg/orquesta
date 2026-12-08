import { useMessages } from "../../i18n";
import type { OptionDoc } from "./intentModel";

/// The right panel of a template editor when no step is picked: what the template is called, what it is
/// for, where its file lives and, for an intent, the options the person turns on when starting a job.
export function TemplateAbout({
  label,
  description,
  file,
  options,
  disabled,
  onLabel,
  onDescription,
  onOption,
  onAddOption,
  onRemoveOption,
}: {
  /** An intent has a visible name; a journey does not (its file name is its name). */
  label?: string;
  description: string;
  file: string;
  /** `undefined` for a journey, which has no options of its own. */
  options?: OptionDoc[];
  disabled: boolean;
  onLabel?: (v: string) => void;
  onDescription: (v: string) => void;
  onOption?: (i: number, patch: Partial<OptionDoc>) => void;
  onAddOption?: () => void;
  onRemoveOption?: (i: number) => void;
}) {
  const t = useMessages().templates;
  return (
    <div className="setting-form insp">
      <h3 className="eyebrow">{t.aboutTemplate}</h3>
      {label != null ? (
        <label className="field">
          <span>{t.visibleName}</span>
          <input value={label} onChange={(e) => onLabel?.(e.target.value)} disabled={disabled} />
        </label>
      ) : null}
      <label className="field">
        <span>{t.description}</span>
        <textarea rows={3} value={description} onChange={(e) => onDescription(e.target.value)} disabled={disabled} />
      </label>
      <p className="grey template-file">{t.file(file)}</p>
      {options ? (
        <div className="field">
          <span>{t.options}</span>
          {options.map((o, i) => (
            <div className="option-row" key={i}>
              <input value={o.name} onChange={(e) => onOption?.(i, { name: e.target.value })} aria-label={`${t.optionNumber(i + 1)} · ${t.optionName}`} placeholder={t.optionName} disabled={disabled} />
              <input value={o.label} onChange={(e) => onOption?.(i, { label: e.target.value })} aria-label={`${t.optionNumber(i + 1)} · ${t.optionLabel}`} placeholder={t.optionLabel} disabled={disabled} />
              <button type="button" className="close" aria-label={t.removeOption(o.name)} onClick={() => onRemoveOption?.(i)} disabled={disabled}>×</button>
              <input className="option-description" value={o.description} onChange={(e) => onOption?.(i, { description: e.target.value })} aria-label={`${t.optionNumber(i + 1)} · ${t.optionDescription}`} placeholder={t.optionDescription} disabled={disabled} />
            </div>
          ))}
          {!disabled ? <button type="button" className="link" onClick={onAddOption}>{t.addOption}</button> : null}
          <small>{t.optionsHelp}</small>
        </div>
      ) : null}
    </div>
  );
}
