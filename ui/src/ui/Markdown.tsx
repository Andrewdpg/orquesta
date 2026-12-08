import { useMemo } from "react";

/// A minimal, safe renderer for the .md files the agent already wrote. It is not a full parser:
/// enough to read reviews, findings and deliverables without opening the terminal. All HTML is
/// escaped before the markdown is interpreted, so a file cannot inject tags.
export function Markdown({ text }: { text: string }) {
  const html = useMemo(() => renderizar(text), [text]);
  return <div className="md" dangerouslySetInnerHTML={{ __html: html }} />;
}

function escape(s: string): string {
  return s.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

function inline(s: string): string {
  let h = escape(s);
  h = h.replace(/`([^`]+)`/g, "<code>$1</code>");
  h = h.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  h = h.replace(/(^|[\s(])\*([^*\n]+)\*/g, "$1<em>$2</em>");
  h = h.replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g, '<a href="$2" target="_blank" rel="noreferrer">$1</a>');
  return h;
}

function tableRow(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, "")
    .replace(/\|$/, "")
    .split("|")
    .map((c) => c.trim());
}

function renderizar(text: string): string {
  const lines = text.replaceAll("\r\n", "\n").split("\n");
  const output: string[] = [];
  let ready: "ul" | "ol" | null = null;
  let paragraph: string[] = [];
  let quote: string[] = [];
  let code: string[] | null = null;

  const closeList = () => {
    if (ready) output.push(`</${ready}>`);
    ready = null;
  };
  const closeParagraph = () => {
    // A line that opens with a bold label («**Evidence.** …») is its own line, not a continuation.
    if (paragraph.length) output.push(`<p>${paragraph.map((l, i) => (i ? (l.startsWith("**") ? "<br>" : " ") : "") + inline(l)).join("")}</p>`);
    paragraph = [];
  };
  const closeQuote = () => {
    if (quote.length) output.push(`<blockquote>${quote.map(inline).join("<br>")}</blockquote>`);
    quote = [];
  };
  const closeBlocks = () => {
    closeList();
    closeParagraph();
    closeQuote();
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (code) {
      if (/^```/.test(line.trim())) {
        output.push(`<pre><code>${escape(code.join("\n"))}</code></pre>`);
        code = null;
      } else {
        code.push(line);
      }
      continue;
    }
    if (/^```/.test(line.trim())) {
      closeBlocks();
      code = [];
      continue;
    }
    if (!line.trim()) {
      closeBlocks();
      continue;
    }

    // A table starts with a row of pipes and continues with the header's row of dashes.
    if (/^\s*\|.*\|\s*$/.test(line) && i + 1 < lines.length && /^\s*\|[\s:|-]+\|\s*$/.test(lines[i + 1])) {
      const rowItems: string[] = [];
      while (i < lines.length && /^\s*\|.*\|\s*$/.test(lines[i])) {
        rowItems.push(lines[i]);
        i++;
      }
      i--;
      const heading = tableRow(rowItems[0]);
      const payload = rowItems.slice(2).map(tableRow);
      output.push(
        `<table><thead><tr>${heading.map((c) => `<th>${inline(c)}</th>`).join("")}</tr></thead><tbody>${payload
          .map((row) => `<tr>${row.map((c) => `<td>${inline(c)}</td>`).join("")}</tr>`)
          .join("")}</tbody></table>`,
      );
      continue;
    }

    const title = line.match(/^(#{1,6})\s+(.+)$/);
    if (title) {
      closeBlocks();
      const n = title[1].length;
      output.push(`<h${n}>${inline(title[2])}</h${n}>`);
      continue;
    }
    const hr = line.match(/^\s*(?:---+|\*\*\*+)\s*$/);
    if (hr) {
      closeBlocks();
      output.push("<hr>");
      continue;
    }
    const quoteLine = line.match(/^>\s?(.*)$/);
    if (quoteLine) {
      closeList();
      closeParagraph();
      quote.push(quoteLine[1]);
      continue;
    }
    const bullet = line.match(/^\s*[-*+]\s+(.+)$/);
    if (bullet) {
      closeParagraph();
      closeQuote();
      if (ready !== "ul") {
        closeList();
        output.push("<ul>");
        ready = "ul";
      }
      output.push(`<li>${inline(bullet[1])}</li>`);
      continue;
    }
    const numbered = line.match(/^\s*\d+[.)]\s+(.+)$/);
    if (numbered) {
      closeParagraph();
      closeQuote();
      if (ready !== "ol") {
        closeList();
        output.push("<ol>");
        ready = "ol";
      }
      output.push(`<li>${inline(numbered[1])}</li>`);
      continue;
    }
    if (ready) closeList();
    if (quote.length) closeQuote();
    paragraph.push(line.trim());
  }

  if (code) output.push(`<pre><code>${escape(code.join("\n"))}</code></pre>`);
  closeBlocks();
  return output.join("\n");
}
