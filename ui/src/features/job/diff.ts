/// `n` is the line number: in the new file for added and context lines, in the old one for removed lines.
export type DiffLine = { kind: "hunk" | "add" | "del" | "ctx"; text: string; n?: number };

/// The lines of a unified diff worth showing: the `@@` markers and what follows them. The header
/// (`diff --git`, `index`, `---`, `+++`) says nothing the page does not already say.
export function parseDiff(text: string): DiffLine[] {
  const out: DiffLine[] = [];
  let inside = false;
  let oldN = 0;
  let newN = 0;
  for (const line of text.split("\n")) {
    if (line.startsWith("@@")) {
      inside = true;
      const at = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
      oldN = at ? Number(at[1]) : 0;
      newN = at ? Number(at[2]) : 0;
      out.push({ kind: "hunk", text: line });
    } else if (!inside || line.startsWith("\\")) {
      continue;
    } else if (line.startsWith("+")) {
      out.push({ kind: "add", text: line.slice(1), n: newN++ });
    } else if (line.startsWith("-")) {
      out.push({ kind: "del", text: line.slice(1), n: oldN++ });
    } else if (line.startsWith(" ")) {
      out.push({ kind: "ctx", text: line.slice(1), n: newN++ });
      oldN++;
    }
  }
  return out;
}

/// «+3 −1»; nothing for a file with no counts (binary, or no record).
export function countsLabel(added?: number | null, removed?: number | null): string {
  return added == null || removed == null ? "" : `+${added} \u2212${removed}`;
}
