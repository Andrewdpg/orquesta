import { errorText } from "../../lib/format";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { fetchOutsideLinks, postLinkAction } from "../../api";
import { useMessages } from "../../i18n";

/** The project's symlinks that leave it: what that means for the steps, and what can be done. */
export function OutsideLinks({ project, readOnly }: { project: string; readOnly: boolean }) {
  const m = useMessages().project;
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const links = useQuery({ queryKey: ["links", project], queryFn: () => fetchOutsideLinks(project) });
  if (links.error) return <p className="notice-line">{links.error.message}</p>;
  if (!links.data?.length) return null;

  async function act(action: "allow" | "replace", link: string, question: string) {
    if (busy || !window.confirm(question)) return;
    setBusy(true);
    setError(null);
    try {
      await postLinkAction(project, action, link);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
      void links.refetch();
    }
  }

  return (
    <div className="outside-links">
      <p className="notice-line">{m.linksTitle}</p>
      <p className="sub">{m.linksHint}</p>
      <ul>
        {links.data.map((l) => (
          <li key={l.link}>
            <code>{l.link}</code> → <code>{l.target}</code>
            {l.readable ? <small> · {m.readable}</small> : null}
            {readOnly ? null : (
              <>
                {l.readable ? null : (
                  <button type="button" className="button" disabled={busy} onClick={() => act("allow", l.link, m.confirmAllow(l.link, l.target))}>
                    {m.allowReading}
                  </button>
                )}
                <button type="button" className="button" disabled={busy} onClick={() => act("replace", l.link, m.confirmReplace(l.link, l.target))}>
                  {m.replaceLink}
                </button>
              </>
            )}
          </li>
        ))}
      </ul>
      {error ? <p className="panel-alert">{error}</p> : null}
    </div>
  );
}
