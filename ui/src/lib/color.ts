import type { CSSProperties } from "react";

// Same L and C across all tones; only the hue changes, in an order that separates consecutive ones. No red or orange:
// red is for braking/error and orange is the brand's.
const hues = [260, 170, 320, 140, 230, 290, 200, 110];

export const PALETTE: readonly { ink: string; background: string; darkInk: string; darkBackground: string }[] =
  hues.map((h) => ({
    ink: `oklch(0.50 0.14 ${h})`,
    background: `oklch(0.96 0.03 ${h})`,
    darkInk: `oklch(0.75 0.14 ${h})`,
    darkBackground: `oklch(0.28 0.05 ${h})`,
  }));

export function projectColor(index: number): (typeof PALETTE)[number] {
  return PALETTE[((index % PALETTE.length) + PALETTE.length) % PALETTE.length];
}

// light-dark() follows the color-scheme that pulso.css sets based on data-theme.
export function projectStyle(index: number): CSSProperties {
  const c = projectColor(index);
  return {
    "--p": `light-dark(${c.ink}, ${c.darkInk})`,
    "--p-f": `light-dark(${c.background}, ${c.darkBackground})`,
  } as CSSProperties;
}
