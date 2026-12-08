import { useEffect, useState } from "react";
import { agoSince } from "../../lib/format";
import { useMessages } from "../../i18n";

// The only functional part of the top bar that the sidebar does not cover:
// when it was last read and how to force a read.
export function Status({
  fetching,
  failed,
  updatedAt,
  readOnly,
  onRefresh,
}: {
  fetching: boolean;
  /** The last read failed and the page shows older data: the server probably stopped. */
  failed: boolean;
  updatedAt: number;
  readOnly: boolean;
  onRefresh: () => void;
}) {
  const m = useMessages().home;
  const [, setTick] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setTick((t) => t + 1), 5000);
    return () => window.clearInterval(id);
  }, []);
  return (
    <button type="button" className={failed ? "state broken-text" : "state"} onClick={onRefresh} title={m.refreshNow} role={failed ? "alert" : undefined}>
      {readOnly ? m.readOnlyPrefix : ""}
      {failed ? m.serverDown(agoSince(updatedAt)) : fetching ? m.updating : m.updated(agoSince(updatedAt))} ↻
    </button>
  );
}
