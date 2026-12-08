
import { errorText } from "../../lib/format";
import { useEffect, useState } from "react";
import { postWorkspaceInit, postWorkspaceOpen, type InitializedWorkspace } from "../../api";
import { Modal } from "../../ui/Modal";
import { FolderPicker } from "../../ui/FolderPicker";
import { useMessages } from "../../i18n";

/** The page of another workspace: the `?w=` the page reads on load. */
function enter(id: string) {
  window.location.assign(`${window.location.pathname}?w=${encodeURIComponent(id)}`);
}

export function OpenWorkspace({ onClose }: { onClose: () => void }) {
  const m = useMessages().workspaces;
  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [picker, setPicker] = useState(false);
  const [proposal, setProposal] = useState<InitializedWorkspace | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // A folder with repos shows what would be written, before writing anything. It waits for the typing
  // to pause, and it is not `busy`: disabling the name input while it loads would drop its focus.
  const [previewing, setPreviewing] = useState(false);
  useEffect(() => {
    setProposal(null);
    if (!path) return;
    let current = true;
    const timer = window.setTimeout(() => {
      setPreviewing(true);
      setError(null);
      postWorkspaceInit(path, name || undefined, false)
        .then((r) => current && setProposal(r))
        .catch((e) => current && setError(errorText(e)))
        .finally(() => current && setPreviewing(false));
    }, 300);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [path, name]);

  async function run(create: boolean) {
    setBusy(true);
    setError(null);
    try {
      if (create) await postWorkspaceInit(path, name || undefined, true);
      enter((await postWorkspaceOpen(path)).id);
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <Modal title={m.title} hint={m.hint} closeLabel={m.close} pinned={busy || picker} onClose={onClose}>
      <div className="modal-form">
        <div className="field">
          <span>{m.folder}</span>
          <div className="folder-select">
            <code title={path}>{path || m.noFolder}</code>
            <button type="button" className="button" onClick={() => setPicker(true)} disabled={busy}>{m.chooseFolder}</button>
          </div>
        </div>
        <label className="field">
          <span>{m.name}</span>
          <input value={name} onChange={(e) => setName(e.target.value)} disabled={busy} />
        </label>
        {path && previewing && !proposal ? <p>{m.proposing}</p> : null}
        {proposal ? (
          <>
            <p>{proposal.exists ? m.exists : m.proposal(proposal.projects.length)}</p>
            <pre className="code">{proposal.text}</pre>
          </>
        ) : null}
        {error ? <p className="panel-alert">{error}</p> : null}
        <div className="modal-actions">
          <button type="button" className="button" onClick={onClose} disabled={busy}>{m.cancel}</button>
          {/* Only the action the folder allows: opening what exists, or creating what is missing. */}
          {proposal?.exists ? (
            <button type="button" className="button primary" onClick={() => void run(false)} disabled={busy}>{busy ? m.working : m.open}</button>
          ) : (
            <button type="button" className="button primary" onClick={() => void run(true)} disabled={busy || !proposal}>{busy ? m.working : m.create}</button>
          )}
        </div>
      </div>
      {picker ? <FolderPicker initial={path || undefined} onClose={() => setPicker(false)} onPick={(r) => { setPath(r); setPicker(false); }} /> : null}
    </Modal>
  );
}
