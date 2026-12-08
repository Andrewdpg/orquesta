import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { setLocale } from "./i18n/index.ts";

setLocale("en");

const SRC = new URL(".", import.meta.url).pathname;

function files(dir: string, ext: RegExp): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? files(join(dir, e.name), ext) : ext.test(e.name) ? [join(dir, e.name)] : [],
  );
}

const tsx = files(SRC, /\.tsx$/);
const css = files(SRC, /\.css$/);
const read = (f: string) => readFileSync(f, "utf8");
const short = (f: string) => f.slice(SRC.length);

// Flattened CSS rules: [selector, body]. @media blocks are traversed, not counted as a rule.
function rules(text: string): [string, string][] {
  const cleaned = text.replace(/\/\*[\s\S]*?\*\//g, "");
  return [...cleaned.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => [m[1].trim(), m[2]]);
}

test("<details> only where the spec allows it", () => {
  const isAllowed = ["PromptBox.tsx", "Settings.tsx", "NodeInspector.tsx"];
  const bad = tsx.filter((f) => /<details/.test(read(f)) && !isAllowed.some((p) => f.endsWith(`/${p}`)));
  assert.deepEqual(bad.map(short), []);
});

test("borders take their color from a token", () => {
  const bad: string[] = [];
  for (const f of css)
    for (const [sel, payload] of rules(read(f)))
      for (const m of payload.matchAll(/(?:^|[;\s])(border(?:-[a-z-]+)?)\s*:\s*([^;]+)/g)) {
        const value = m[2].trim();
        if (/^(none|0)\b/.test(value) || /^\d+px solid transparent$/.test(value) || /:focus-visible/.test(sel) || /border-radius/.test(m[1])) continue;
        if (!/var\(--(border|border-strong|accent|danger|ok|warn|text|text-muted)\)/.test(value)) bad.push(`${short(f)}: ${sel} { ${m[1]}: ${value} }`);
      }
  assert.deepEqual(bad, []);
});

test("no 1px box-shadow hairlines as fake borders", () => {
  const bad = css.flatMap((f) =>
    rules(read(f)).filter(([, c]) => /box-shadow\s*:\s*(inset\s+)?0\s+-?[01]px\s+0\s+(0\s+)?(var|#|rgb)/.test(c)).map(([s]) => `${short(f)}: ${s}`),
  );
  assert.deepEqual(bad, []);
});

test("no external resources", () => {
  const bad = [...css, ...tsx].filter((f) => /fonts\.googleapis|@import\s+url\(\s*["']?https?:/.test(read(f)));
  assert.deepEqual(bad.map(short), []);
});

test("uppercase only in the section-label rule", () => {
  const upper = css.flatMap((f) => rules(read(f)).filter(([, c]) => /text-transform\s*:\s*uppercase/.test(c)).map(([s]) => `${short(f)}: ${s}`));
  assert.equal(upper.length, 1, upper.join("\n"));
  assert.match(upper[0], /\.eyebrow/);
});
