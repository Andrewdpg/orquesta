import { Segmented } from "../../ui/Segmented";
import type { IntentView } from "../../api";
import { useMessages } from "../../i18n";
import { effective, labelOf, stepsFor, usable } from "./intents";

/// The chips of the intents the project offers, and, for the chosen one, what will happen and its options.
/// No chip chosen is the box as it always was.
// The order the mock fixes; an intent of the project's own goes after them.
const ORDER = ["build", "fix", "design", "investigate"];
const rank = (name: string) => (ORDER.includes(name) ? ORDER.indexOf(name) : ORDER.length);

export function IntentChips({
  intents,
  chosen,
  onChoose,
  onOptions,
  disabled,
}: {
  intents: IntentView[];
  chosen: string | null;
  onChoose: (name: string) => void;
  onOptions: (on: string[]) => void;
  disabled: boolean;
}) {
  const m = useMessages().chat;
  const offered = [...usable(intents)].sort((a, b) => rank(a.name) - rank(b.name));
  if (!offered.length) return null;

  return (
    <>
      <Segmented selected={chosen} className="intent-chips" role="group" aria-label={m.intentsLabel}>
        {offered.map((i) => (
          <button
            key={i.name}
            type="button"
            className={i.name === chosen ? "intent-chip on" : "intent-chip"}
            aria-pressed={i.name === chosen}
            title={i.built_in ? (m.intentHints[i.name] ?? i.description) : i.description}
            disabled={disabled}
            onClick={() => {
              if (i.name === chosen) return;
              onChoose(i.name);
              onOptions([]);
            }}
          >
            {labelOf(i, m.intentNames)}
          </button>
        ))}
      </Segmented>
    </>
  );
}

/// The strip under the box, always there: what will happen with the chosen intent, or with a direct start.
export function WhatWillHappen({
  intents,
  chosen,
  options,
  onOptions,
  disabled,
  fallback,
}: {
  intents: IntentView[];
  chosen: string | null;
  options: string[];
  onOptions: (on: string[]) => void;
  disabled: boolean;
  /** What to say when no intent is chosen (a direct start, or a project that offers none). */
  fallback: string;
}) {
  const m = useMessages().chat;
  const offered = usable(intents);
  const asked = offered.find((i) => i.name === chosen);
  // What the job would really start with: «fix» without checks to verify with starts as «build».
  const shown = asked ? effective(offered, asked) : null;
  return (
    <div className="intent-card">
      {asked && shown ? (
        <>
          {shown !== asked ? <p className="intent-degraded">{m.degradedNote(labelOf(asked, m.intentNames), labelOf(shown, m.intentNames))}</p> : null}
          <div className="intent-title">{m.whatWillHappen(labelOf(shown, m.intentNames))}</div>
          <ol className="intent-steps">
            <li>{m.writesPlan}</li>
            <li className="approval">{m.youApprovePlan}</li>
            {stepsFor(shown, options).map((s, i) => (
              <li key={`${s.name}-${i}`} className={s.kind === "approval" ? "approval" : undefined} title={s.task ?? undefined}>
                {m.stepKinds[s.kind as keyof typeof m.stepKinds] ?? s.name}
                {s.by_policy ? <small className="step-agent"> · {s.by_policy}</small> : null}
              </li>
            ))}
            <li className="approval">{m.youApprove}</li>
          </ol>
          {shown.options.map((o) => (
            <label key={o.name} className="intent-option" title={shown.built_in ? undefined : o.description}>
              <input
                type="checkbox"
                checked={options.includes(o.name)}
                disabled={disabled}
                onChange={(e) => onOptions(e.target.checked ? [...options, o.name] : options.filter((x) => x !== o.name))}
              />{" "}
              {labelOf({ ...o, built_in: shown.built_in }, m.optionNames)}
            </label>
          ))}
        </>
      ) : (
        <>
          <div className="intent-title">{m.whatWillHappenDirect}</div>
          <p className="intent-direct">{fallback}</p>
        </>
      )}
    </div>
  );
}
