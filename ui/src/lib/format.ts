import { msg } from "../i18n/index.ts";

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

export function fileName(path: string): string {
  return path.split("/").filter(Boolean).at(-1) ?? path;
}

export function cost(usd: number): string {
  return `$${usd.toFixed(2)}`;
}

export function ago(seconds: number | null | undefined): string {
  if (seconds == null) return msg().format.noData;
  if (seconds < 60) return `${seconds}s`;
  const m = Math.floor(seconds / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

export function agoSince(ms: number): string {
  const s = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  return ago(s);
}

export function plural(n: number, singular: string, plural_: string): string {
  return n === 1 ? `${n} ${singular}` : `${n} ${plural_}`;
}

export function isOld(seconds: number | null | undefined): boolean {
  return seconds == null || seconds > 300;
}

export function dateOf(unix: number | null | undefined): string {
  if (!unix) return "";
  return new Date(unix * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function duration(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  if (m < 60) return `${m}m ${s}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

/// An engine message for a person: «…» in place of backticks, and a path cut to its last two parts.
export function plain(message: string): string {
  return message.replace(/`([^`]+)`/g, (_, s: string) => `«${s.startsWith("/") ? s.split("/").filter(Boolean).slice(-2).join("/") : s}»`);
}

/** The message of whatever a `catch` or a failed query handed over. */
export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
