import test from "node:test";
import assert from "node:assert/strict";
import { PALETTE, projectColor } from "./color.ts";
import { setLocale } from "../i18n/index.ts";

setLocale("en");

const part = (s: string) => s.match(/oklch\(([\d.]+) ([\d.]+) ([\d.]+)\)/)!.slice(1).map(Number);
const lum = (s: string) => part(s)[0];
const hue = (s: string) => part(s)[2];

test("cycles when there are more projects than palette colors", () =>
  assert.deepEqual(projectColor(PALETTE.length + 2), projectColor(2)));
test("no palette color falls in red or orange", () => {
  for (const c of PALETTE) { const h = hue(c.ink); assert.ok(h > 60 && h < 340, `${c.ink} hue ${h}`); }
});
test("same lightness in light mode", () => {
  const ls = PALETTE.map((c) => lum(c.ink));
  assert.ok(Math.max(...ls) - Math.min(...ls) <= 0.03, `L ${ls}`);
});

function srgb(s: string): [number, number, number] {
  const [L, C, H] = part(s);
  const a = C * Math.cos((H * Math.PI) / 180), b = C * Math.sin((H * Math.PI) / 180);
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s3 = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const linRgb = [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s3,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s3,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s3,
  ];
  return linRgb.map((v) => Math.min(1, Math.max(0, v))) as [number, number, number];
}
const rel = (s: string) => { const [r, g, b] = srgb(s); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
const contrast = (a: string, b: string) => {
  const [x, y] = [rel(a), rel(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

test("ink on its background meets AA in both themes", () => {
  for (const c of PALETTE) {
    const light = contrast(c.ink, c.background), dark = contrast(c.darkInk, c.darkBackground);
    assert.ok(light >= 4.5, `claro hue ${hue(c.ink)}: ${light.toFixed(2)}`);
    assert.ok(dark >= 4.5, `oscuro hue ${hue(c.ink)}: ${dark.toFixed(2)}`);
  }
});
