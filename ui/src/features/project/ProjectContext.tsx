import { errorText } from "../../lib/format";
import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { postProjectContext, type Project } from "../../api";
import { FolderPicker } from "../../ui/FolderPicker";
import { useMessages } from "../../i18n";

/// The folders and files outside the project that every job of it may read. The whole list is saved on each
/// change; the server validates it like `--context`, so a path that does not exist or is inside is refused.
export function ProjectContext({
  project,
  workspace,
  editable,
}: {
  project: Project;
  /** What the workspace this page belongs to gives every job of its projects (read-only here). */
  workspace: { name: string; context: string[] };
  editable: boolean;
}) {
  const m = useMessages().project;
  const queryClient = useQueryClient();
  const [path, setPath] = useState("");
  const [picker, setPicker] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function save(paths: string[]) {
    setSaving(true);
    setError(null);
    try {
      await postProjectContext(project.id, paths);
      await queryClient.invalidateQueries({ queryKey: ["workspace"] });
      setPath("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    <section>
      <h2>{m.contextTitle}</h2>
      <p className="grey">{m.contextHint}</p>
      {workspace.context.length ? (
        <>
          <h3>{m.contextFromWorkspace(workspace.name)}</h3>
          <ul className="changes-files">
            {workspace.context.map((p) => (
              <li key={p}><code>{p}</code></li>
            ))}
          </ul>
          <p className="grey">{m.contextWorkspaceHint}</p>
        </>
      ) : null}
      <h3>{m.contextOfProject}</h3>
      {project.context.length ? (
        <ul className="changes-files">
          {project.context.map((p) => (
            <li key={p}>
              <code>{p}</code>
              {editable ? (
                <button type="button" className="link" disabled={saving} onClick={() => void save(project.context.filter((x) => x !== p))}>
                  {m.contextRemove}
                </button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : (
        <p className="grey">{m.contextNone}</p>
      )}
      {editable ? (
        <div className="setting-row">
          <input value={path} onChange={(e) => setPath(e.target.value)} placeholder={m.contextPlaceholder} disabled={saving} />
          <button type="button" className="button" disabled={saving} onClick={() => setPicker(true)}>{m.chooseFolder}</button>
          <button type="button" className="button" disabled={saving || !path.trim()} onClick={() => void save([...project.context, path.trim()])}>
            {saving ? m.contextSaving : m.contextAdd}
          </button>
        </div>
      ) : null}
      {error ? <p className="panel-alert">{error}</p> : null}
      {picker ? <FolderPicker initial={project.root} onClose={() => setPicker(false)} onPick={(r) => { setPath(r); setPicker(false); }} /> : null}
    </section>
  );
}
