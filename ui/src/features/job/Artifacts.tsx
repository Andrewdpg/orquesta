import { useQuery } from "@tanstack/react-query";
import { fetchArtifact } from "../../api";
import { bytes, fileName, errorText } from "../../lib/format";
import { artifactLabel, type VisibleFile } from "./artifacts";
import { FileTree } from "../../ui/FileTree";
import { Markdown } from "../../ui/Markdown";
import { useMessages } from "../../i18n";

function Content({ text, kind }: { text: string; kind: string }) {
  if (kind === "md") return <Markdown text={text} />;
  if (kind === "diff" || kind === "patch") {
    return (
      <pre className="code">
        {text.split("\n").map((l, i) => (
          <span key={i} className={l.startsWith("+") ? "more" : l.startsWith("-") ? "less" : undefined}>{l}{"\n"}</span>
        ))}
      </pre>
    );
  }
  return <pre className="code">{text}</pre>;
}

/// The Files tab: what the job produced by kind on the left, the file that is open on the right.
export function Artifacts({
  projectId,
  job,
  files,
  viewing,
  onView,
}: {
  projectId: string;
  job: string;
  files: VisibleFile[];
  viewing: VisibleFile | null;
  onView: (a: VisibleFile | null) => void;
}) {
  const m = useMessages().job;
  const content = useQuery({
    queryKey: ["artifact", projectId, job, viewing?.path, viewing?.area],
    queryFn: () => fetchArtifact(projectId, job, viewing!.path, viewing!.area),
    enabled: !!viewing,
  });

  return (
    <div className={`tab-body tab-split panes files-tab${viewing ? "" : " nofile"}`} aria-label={m.filesAria}>
      <aside className="tab-side tab-side-left">
        <FileTree files={files} onView={onView} selected={viewing?.path ?? null} />
      </aside>
      {viewing ? (
      <div className="tab-main">
          <>
            <h3>{fileName(viewing.path)}</h3>
            <p className="grey"><code>{viewing.path}</code> · {artifactLabel(viewing)} · {bytes(viewing.bytes)}</p>
            {content.isPending ? <p className="grey">{m.readingFile}</p> : null}
            {content.isError ? <p className="broken-text">{errorText(content.error)}</p> : null}
            {content.data ? <Content text={content.data.text} kind={viewing.kind} /> : null}
          </>
      </div>
      ) : null}
    </div>
  );
}
