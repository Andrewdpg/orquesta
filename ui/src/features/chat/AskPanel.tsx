import { useEffect, useRef, useState } from "react";
import { postAsk, type Asked, type Project } from "../../api";
import { useMessages } from "../../i18n";
import { cost, duration, errorText } from "../../lib/format";
import { Markdown } from "../../ui/Markdown";

type Exchange = { question: string; answer?: Asked; error?: string };

/// The side panel of the quick question: one read-only agent answers about the project. Nothing is kept: the
/// exchanges live in this component and go with it when the panel closes.
export function AskPanel({
  project,
  onClose,
  onConvert,
}: {
  project: Project;
  onClose: () => void;
  /** Opens the home box with this intent chosen and the question as its task. */
  onConvert: (intent: string, question: string) => void;
}) {
  const m = useMessages();
  const t = m.ask;
  const [draft, setDraft] = useState("");
  const [exchanges, setExchanges] = useState<Exchange[]>([]);
  const [pending, setPending] = useState(false);
  const abort = useRef<AbortController | null>(null);
  const bottom = useRef<HTMLDivElement | null>(null);

  // Closing the panel drops the question in flight: nobody is waiting for its answer.
  useEffect(() => () => {
    abort.current?.abort();
  }, []);
  useEffect(() => {
    bottom.current?.scrollIntoView?.({ block: "end" });
  }, [exchanges, pending]);

  async function send() {
    const question = draft.trim();
    if (!question || pending) return;
    setDraft("");
    setPending(true);
    setExchanges((xs) => [...xs, { question }]);
    abort.current = new AbortController();
    try {
      const answer = await postAsk(project.id, { question, model: project.default_model }, abort.current.signal);
      setExchanges((xs) => xs.map((x, i) => (i === xs.length - 1 ? { ...x, answer } : x)));
    } catch (e) {
      if (abort.current?.signal.aborted) return;
      setExchanges((xs) => xs.map((x, i) => (i === xs.length - 1 ? { ...x, error: errorText(e) } : x)));
    } finally {
      setPending(false);
    }
  }

  const last = exchanges.at(-1);
  return (
    <aside className="ask-panel" aria-label={t.title}>
      <div className="ask-head">
        <div>
          <div className="k">{t.title}</div>
          <p className="grey">{t.note(project.name)}</p>
        </div>
        <button type="button" className="close" aria-label={t.close} onClick={onClose}>×</button>
      </div>
      <div className="ask-body">
        {exchanges.map((x, i) => (
          <div key={i} className="ask-exchange">
            <p className="ask-question">{x.question}</p>
            {x.answer ? (
              <>
                <Markdown text={x.answer.text} />
                {x.answer.read.length ? <p className="grey ask-read">{t.filesRead}: {x.answer.read.join(" · ")}</p> : null}
                <p className="grey ask-cost">{[cost(x.answer.cost_usd), duration(x.answer.seconds), x.answer.agent].join(" · ")}</p>
              </>
            ) : x.error ? (
              <p className="notice-line" role="alert"><b>{t.failed}</b> {x.error}</p>
            ) : (
              <p className="grey" role="status">{t.thinking}</p>
            )}
          </div>
        ))}
        {last?.answer ? (
          <div className="ask-convert">
            <p className="grey">{t.convertLead}</p>
            <div className="intent-chips">
              {(["design", "investigate"] as const).map((intent) => (
                <button key={intent} type="button" className="intent-chip" onClick={() => onConvert(intent, last.question)}>
                  {m.chat.intentNames[intent]}
                </button>
              ))}
            </div>
          </div>
        ) : null}
        <div ref={bottom} />
      </div>
      <form className="ask-form" onSubmit={(e) => { e.preventDefault(); void send(); }}>
        <input value={draft} onChange={(e) => setDraft(e.target.value)} placeholder={t.placeholder(project.name)} aria-label={t.placeholder(project.name)} disabled={pending} />
        <button type="submit" className="button primary" disabled={pending || !draft.trim()} aria-label={t.send}>↑</button>
      </form>
    </aside>
  );
}
