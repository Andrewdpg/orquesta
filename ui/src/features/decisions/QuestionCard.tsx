import { useState } from "react";
import type { ActionRequest, Decision } from "../../api";
import { useMessages } from "../../i18n";
import { isToInvestigate } from "./questions";

/// A question that stops work, asked as a card: its options one click away, a box for another answer, and the
/// other ways out below. Each way out is one action of the engine; nothing here is new.
export function QuestionCard({
  project,
  job,
  d,
  investigating,
  readOnly,
  busy,
  onAction,
}: {
  project: string;
  job: string;
  d: Decision;
  investigating: ReadonlySet<string>;
  readOnly: boolean;
  busy: boolean;
  onAction: (s: ActionRequest) => Promise<boolean>;
}) {
  const m = useMessages().decisions;
  const [text, setText] = useState("");
  const off = busy || readOnly;
  const decide = (output: "answer" | "assumption" | "delegate", value?: string) =>
    onAction({ project, job, action: "decide", question: d.id, output, text: value || undefined });
  const typed = text.trim();
  return (
    <article className="question-card" aria-label={d.id}>
      <div className="question-card-origin">
        <span className="chip">{d.id}</span>
        {m.blocksLabel}: {d.depends}
      </div>
      <h4>{d.question}</h4>
      {d.options.length ? (
        <div className="question-card-options">
          {d.options.map((o) => (
            <button key={o} type="button" className="option-pill" disabled={off} onClick={() => void decide("answer", o)}>{o}</button>
          ))}
        </div>
      ) : null}
      <form
        className="question-card-answer"
        onSubmit={(e) => {
          e.preventDefault();
          if (typed) void decide("answer", typed);
        }}
      >
        <input value={text} onChange={(e) => setText(e.target.value)} placeholder={m.writeYourAnswer} aria-label={m.yourAnswer} disabled={off} />
        <button type="submit" className="button primary" disabled={off || !typed}>{m.outputs.answer.title}</button>
      </form>
      {readOnly ? null : (
        <div className="question-card-exits">
          {m.otherWay}
          <button type="button" className="link-button" disabled={off || !typed} title={typed ? undefined : m.assumeNeedsText} onClick={() => void decide("assumption", typed)}>
            {m.assumeMark}
          </button>
          <button type="button" className="link-button" disabled={off} onClick={() => void decide("delegate")}>{m.authorDecides}</button>
          {isToInvestigate(d, investigating) ? null : (
            <button type="button" className="link-button" disabled={off} onClick={() => void onAction({ project, job, action: "research", question: d.id })}>
              {m.outputs.research.title}
            </button>
          )}
        </div>
      )}
    </article>
  );
}
