import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const SRC = join(import.meta.dirname, "..");
const tokens = readFileSync(join(SRC, "styles/tokens.css"), "utf8");

// Files allowed to write color literals: the tokens themselves and the per-project hue generator.
const ALLOWED = new Set(["styles/tokens.css", "lib/color.ts"]);
const LITERAL = /#[0-9a-fA-F]{3,8}\b|\brgba?\(|\bhsla?\(|\boklch\(|\boklab\(|\bhwb\(|\blch\(|\blab\(/;

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) return name === "generated" ? [] : walk(p);
    return /\.(css|ts|tsx)$/.test(name) && !/\.test\.ts$/.test(name) ? [p] : [];
  });
}

function block(selector: string): Record<string, string> {
  const open = tokens.indexOf(selector);
  assert.ok(open >= 0, `tokens.css has no ${selector} block`);
  const body = tokens.slice(tokens.indexOf("{", open) + 1, tokens.indexOf("\n}", open));
  return Object.fromEntries([...body.matchAll(/(--[a-z0-9-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]));
}

const light = block(":root");
const dark = block('[data-theme="dark"]');

test("no color literal outside tokens.css and lib/color.ts", () => {
  const offenders = walk(SRC)
    .filter((f) => !ALLOWED.has(relative(SRC, f)))
    .flatMap((f) =>
      readFileSync(f, "utf8")
        .split("\n")
        .map((line, i) => ({ f: relative(SRC, f), i: i + 1, line }))
        .filter(({ line }) => LITERAL.test(line.replace(/\/\/.*$/, "")))
        .map(({ f, i, line }) => `${f}:${i}  ${line.trim()}`),
    );
  assert.deepEqual(offenders, [], "use a token from styles/tokens.css, or add one there");
});

test("light and dark define the same tokens", () => {
  assert.deepEqual(Object.keys(dark).sort(), Object.keys(light).sort().filter((k) => k in dark));
  const missing = Object.keys(light).filter((k) => !(k in dark) && !["--r-s", "--r-m", "--r-l", "--ease", "--t-fast", "--t-base", "--pad", "--font", "--font-display", "--mono"].includes(k));
  assert.deepEqual(missing, [], "a color token exists in light but not in dark");
});

test("every var(--x) used is defined somewhere", () => {
  const all = walk(SRC).map((f) => readFileSync(f, "utf8")).join("\n") + tokens;
  const defined = new Set([...all.matchAll(/["']?(--[a-z0-9-]+)["']?\s*:/g)].map((m) => m[1]));
  const used = new Set([...all.matchAll(/var\((--[a-z0-9-]+)/g)].map((m) => m[1]));
  assert.deepEqual([...used].filter((u) => !defined.has(u)), []);
});

// WCAG relative luminance contrast for the pairs a person actually reads.
function lum(hex: string): number {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
const ratio = (a: string, b: string) => (Math.max(lum(a), lum(b)) + 0.05) / (Math.min(lum(a), lum(b)) + 0.05);

const PAIRS: [string, string][] = [
  ["--text", "--surface"],
  ["--text", "--surface-sunken"],
  ["--text-muted", "--surface"],
  ["--text-muted", "--surface-sunken"],
  ["--on-accent", "--accent"],
  ["--danger", "--surface"],
  ["--danger", "--danger-bg"],
  ["--warn", "--warn-bg"],
  ["--ok-ink", "--ok-bg"],
  ["--ok-ink", "--surface"],
];

for (const [name, theme] of [["light", light], ["dark", dark]] as const) {
  test(`text on its background is at least 4.5:1 (${name})`, () => {
    const merged = { ...light, ...theme };
    const low = PAIRS.map(([fg, bg]) => ({ fg, bg, r: ratio(merged[fg], merged[bg]) })).filter((p) => p.r < 4.5);
    assert.deepEqual(low.map((p) => `${p.fg} on ${p.bg}: ${p.r.toFixed(2)}`), []);
  });
}

// ---- shape and borders: ratchets. The old mix of radii and outlines may only shrink; batch 3 of the redesign reaches 0. ----
const pulso = readFileSync(join(SRC, "styles/pulso.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const declarations = (prop: RegExp) => [...pulso.matchAll(/(?:^|[;{\s])([a-z-]+)\s*:\s*([^;}]+)[;}]/g)].filter((m) => prop.test(m[1])).map((m) => m[2].trim());

const RADIUS_LITERAL_BUDGET = 0;
const COLORED_BORDER_BUDGET = 0;

test("pulso.css hard-coded radii do not grow", () => {
  const literal = declarations(/^border-radius$/).filter((v) => !/^var\(--r-(s|m|l)\)$/.test(v) && v !== "0" && v !== "50%");
  assert.ok(literal.length <= RADIUS_LITERAL_BUDGET, `${literal.length} radius literals, budget ${RADIUS_LITERAL_BUDGET}: use --r-s, --r-m or --r-l`);
});

test("pulso.css visible borders do not grow", () => {
  const colored = declarations(/^border(-top|-right|-bottom|-left)?$/).filter((v) => !/^(0|none)$/.test(v) && !v.includes("transparent"));
  assert.ok(colored.length <= COLORED_BORDER_BUDGET, `${colored.length} visible borders, budget ${COLORED_BORDER_BUDGET}: separate by tone or shadow instead`);
});

test("shape, depth and motion tokens exist", () => {
  for (const k of ["--r-s", "--r-m", "--r-l", "--ease", "--t-fast", "--t-base", "--font-display"]) assert.ok(k in light, `${k} missing in :root`);
  assert.ok("--surface-raised" in light && "--surface-raised" in dark, "--surface-raised must exist in light and dark");
});

for (const [name, theme] of [["light", light], ["dark", dark]] as const) {
  test(`text on raised surface is at least 4.5:1 (${name})`, () => {
    const merged = { ...light, ...theme };
    for (const fg of ["--text", "--text-muted"]) assert.ok(ratio(merged[fg], merged["--surface-raised"]) >= 4.5, `${fg} on --surface-raised`);
  });
}

test("shared components carry no visible border", () => {
  const EXACT = [".in-progress button", ".button", ".chip", ".intent-chip", ".intent-chip.on", ".intent-card", ".run-card", ".run-card.live", ".box-panel > section", ".job-tabs"];
  const FIELDS = [":where(select", ".setting-form .field", ".modal-form .field", ".provider-card input", ".provider-card select", ".map-field input", ".map-editor select", ".box-panel input", ".setting-row input", ".question-card-answer input"];
  const offenders: string[] = [];
  for (const m of pulso.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const parts = m[1].split(",").map((x) => x.replace(/\s+/g, " ").trim());
    if (!parts.some((x) => EXACT.includes(x) || FIELDS.some((f) => x.startsWith(f)))) continue;
    for (const d of m[2].matchAll(/(?:^|[;\s])(border(?:-top|-right|-bottom|-left)?)\s*:\s*([^;]+)/g)) {
      const v = d[2].trim();
      if (v !== "0" && v !== "none" && !v.includes("transparent")) offenders.push(`${parts[0]} { ${d[1]}: ${v} }`);
    }
  }
  assert.deepEqual(offenders, []);
});

test("opening the advanced panel never reflows the page", () => {
  assert.ok(!/:has\(\.box-panel\)/.test(pulso), "a :has(.box-panel) rule reflows the home layout when the panel opens");
  assert.match(pulso, /\.box-panel\s*\{[^}]*position:\s*absolute/, ".box-panel must float (position: absolute)");
});

test("fields stay visible on tinted containers and the prompt box has a single focus ring", () => {
  assert.match(pulso, /:where\(\.card, \.box, \.run-card, \.intent-card, \.wait-card\) :where\(input:not\(\[type="checkbox"\], \[type="radio"\]\), select, textarea\)\s*\{\s*background:\s*var\(--surface\)/);
  assert.match(pulso, /\.box textarea:focus-visible\s*\{[^}]*box-shadow:\s*none/);
});
