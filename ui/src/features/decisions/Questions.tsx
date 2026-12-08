import { useState } from "react";
import type { ActionRequest, Decision, QuestionLevel } from "../../api";
import { howLongAgo } from "../home/order";
import { useMessages } from "../../i18n";
import { questionsOrder, isToInvestigate } from "./questions";

type Output = "answer" | "assumption" | "delegate" | "research" | "block";

type MarkKey = "markOpen" | "markAnswered" | "markAssumption" | "markDelegated" | "markResearched" | "markOutOfScope";

const MARK_LABEL: Record<Decision["mark"], MarkKey> = {
  open: "markOpen",
  answered: "markAnswered",
  assumption: "markAssumption",
  delegated: "markDelegated",
  researched: "markResearched",
  out_of_scope: "markOutOfScope",
};

const OUTPUTS: Output[] = ["answer", "assumption", "delegate", "research", "block"];

/// The questions of a task, one per line. Choosing one shows its detail and, to decide, first
/// the output is chosen and then confirmed: a single click sends nothing.
export function Questions({
  project,
  job,
  decisions,
  investigating,
  marks,
  readOnly,
  busy,
  onAction,
  compact = false,
}: {
  project: string;
  job: string;
  decisions: Decision[];
  investigating: ReadonlySet<string>;
  marks: Record<string, [string, number][]> | null;
  readOnly: boolean;
  busy: boolean;
  onAction: (s: ActionRequest) => Promise<boolean>;
  /** For the side panel: the line wraps onto two short lines. */
  compact?: boolean;
}) {
  const [chosen, setChosen] = useState<string | null>(null);
  const [output, setOutput] = useState<Output | null>(null);
  const [text, setText] = useState("");
  const [optionButton, setOption] = useState<string | null>(null);
  const [chosenLevel, setChosenLevel] = useState<{ id: string; level: QuestionLevel } | null>(null);
  // A question already decided only shows its outputs if the person asks to change it.
  const [changing, setChanging] = useState(false);
  const nowSeconds = Math.floor(Date.now() / 1000);
  const m = useMessages().decisions;

  const choose = (id: string) => {
    setChosen(chosen === id ? null : id);
    setOutput(null);
    setText("");
    setOption(null);
    setChosenLevel(null);
    setChanging(false);
  };

  const confirmAction = async (d: Decision) => {
    if (!output) return;
    const base = { project, job };
    const value = output === "assumption" ? (optionButton ?? text.trim()) : text.trim();
    const ok =
      output === "research"
        ? await onAction({ ...base, action: "research", question: d.id })
        : await onAction({
            ...base,
            action: "decide",
            question: d.id,
            output,
            text: value || undefined,
            level: output === "block" ? (chosenLevel?.id === d.id ? chosenLevel.level : d.level) : undefined,
          });
    if (ok) choose(d.id);
  };

  // Closes the question as out of scope: no text, nothing waits for it.
  const decideOutOfScope = async (d: Decision) => {
    const ok = await onAction({ project, job, action: "decide", question: d.id, output: "out_of_scope" });
    if (ok) choose(d.id);
  };

  if (!decisions.length) return null;

  return (
    <ul className={`questions${compact ? " compact" : ""}`}>
      {questionsOrder(decisions, investigating).map((d) => {
        const open = chosen === d.id;
        const places = marks?.[d.id] ?? [];
        const ready =
          output === "answer" ? Boolean(text.trim()) : output === "assumption" ? Boolean(optionButton ?? text.trim()) : output !== null;
        return (
          <li key={d.id} className={`question ${d.mark}${open ? " chosen" : ""}`}>
            <button type="button" className="question-row" aria-expanded={open} onClick={() => choose(d.id)}>
              <span className="question-id">{d.id}</span>
              <span className={`chip-level ${d.level}`}>{m.levels[d.level]}</span>
              <span className="question-text">
                <span className="t">{d.question}</span>
              </span>
              <span className="question-state">
                {d.mark === "open" && !isToInvestigate(d, investigating) ? (
                  <span className="question-cta">{m.outputs.answer.title}</span>
                ) : (
                  <>
                    <b className={`decision-mark ${d.mark}`}>{isToInvestigate(d, investigating) ? m.toInvestigate : m[MARK_LABEL[d.mark]]}</b>
                    <small>{howLongAgo(d.unix, nowSeconds)}</small>
                  </>
                )}
              </span>
            </button>

            {open ? (
              <div className="question-detail">
                <p className="grey">{d.level === "free" ? m.dependsLabel : m.blocksLabel}: {d.depends}</p>
                {d.answers ? <p className="grey">{m.answersLabel}: {d.answers}</p> : null}
                {isToInvestigate(d, investigating) ? <p className="grey">{m.investigatedBy(d.is_discovered ?? "")}</p> : null}
                {d.decision ? (
                  <p>
                    <span className="grey">{m.decisionLabel}:</span> {d.decision}
                    {d.why ? <><br /><span className="grey">{m.whyLabel}:</span> {d.why}</> : null}
                  </p>
                ) : null}
                {!d.decision && d.why ? <p className="grey">{m.whyLabel}: {d.why}</p> : null}
                {places.length ? (
                  <p className="grey">
                    {m.marksInCode}: {places.map(([a, l]) => `${a}:${l}`).join(" · ")}
                  </p>
                ) : null}
                {d.history.length > 1 ? (
                  <p className="grey">
                    {m.beforeLabel}: {d.history.slice(0, -1).map((h) => `${m[MARK_LABEL[h.mark]]}${h.decision ? ` (${h.decision})` : ""}`).join(" → ")}
                  </p>
                ) : null}

                {readOnly ? null : d.mark !== "open" && !changing ? (
                  <div>
                    <button type="button" className="button" disabled={busy} onClick={() => setChanging(true)}>{m.changeDecision}</button>
                  </div>
                ) : (
                  <>
                    <div>
                      <button type="button" className="button" disabled={busy} onClick={() => void decideOutOfScope(d)}>
                        {m.outOfScope}
                      </button>
                    </div>
                    <div className="question-outputs" role="group" aria-label={d.mark === "open" ? m.howToDecide : m.changeTheDecision}>
                      {OUTPUTS.map((s) => (
                        <button
                          key={s}
                          type="button"
                          className="button"
                          aria-pressed={output === s}
                          disabled={busy}
                          onClick={() => { setOutput(s); setOption(null); }}
                        >
                          {m.outputs[s].title}
                        </button>
                      ))}
                    </div>
                    {output ? (
                      <div className="question-form">
                        <p className="grey">{m.outputs[output].explains}</p>
                        {output === "assumption" && d.options.length ? (
                          <div className="question-options" role="radiogroup" aria-label={m.options}>
                            {d.options.map((o) => (
                              <button key={o} type="button" role="radio" aria-checked={optionButton === o} className="option-question" onClick={() => { setOption(o); setText(""); }}>
                                {o}
                              </button>
                            ))}
                          </div>
                        ) : null}
                        {output === "answer" || output === "assumption" ? (
                          <textarea
                            value={text}
                            onChange={(e) => { setText(e.target.value); setOption(null); }}
                            placeholder={output === "answer" ? m.yourAnswer : d.options.length ? m.orAnotherOption : m.assumptionPlaceholder}
                          />
                        ) : null}
                        {output === "block" ? (
                          <div className="opciones">
                            {(["short", "partial", "free"] as const).map((n) => (
                              <label key={n} className="seen">
                                <input
                                  type="radio"
                                  name={`level-${d.id}`}
                                  checked={(chosenLevel?.id === d.id ? chosenLevel.level : d.level) === n}
                                  onChange={() => setChosenLevel({ id: d.id, level: n })}
                                /> {m.levels[n]}
                              </label>
                            ))}
                          </div>
                        ) : null}
                        <div className="actions">
                          <button type="button" className="button primary" disabled={busy || !ready} onClick={() => void confirmAction(d)}>
                            {m.confirm}
                          </button>
                          <button type="button" className="button" onClick={() => setOutput(null)}>{m.cancel}</button>
                        </div>
                      </div>
                    ) : null}
                  </>
                )}
              </div>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}
