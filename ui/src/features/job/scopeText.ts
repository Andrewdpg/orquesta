import type { Messages } from "../../i18n/types";
import type { ScopeLike } from "../decisions/scopeOffer";

/// The texts of the scope, from the catalog.
export type ScopeTexts = Messages["job"]["scope"];

/// A job's scope as the UI reads it: the three path lists, each optional on the wire.
export type ScopeFields = ScopeLike & { context?: string[] };

/// The paths of a textarea: one per line, trimmed, without blanks or repeats.
export function parsePaths(text: string): string[] {
  return [...new Set(text.split("\n").map((line) => line.trim()).filter(Boolean))];
}

/// The paths as the textarea shows them: one per line.
export const pathsText = (paths?: string[]): string => (paths ?? []).join("\n");

export function isScopeEmpty(scope: ScopeFields): boolean {
  return !scope.inside?.length && !scope.outside?.length && !scope.context?.length;
}

/// The chip of the job header and of the step views: «Scope: 2 in · 1 out», or «No scope».
export function scopeChipLabel(scope: ScopeFields, t: ScopeTexts): string {
  if (isScopeEmpty(scope)) return t.none;
  const inside = scope.inside?.length ?? 0;
  const outside = scope.outside?.length ?? 0;
  const read = scope.context?.length ?? 0;
  return read ? t.chipRead(inside, outside, read) : t.chip(inside, outside);
}

/// The message the existing fix action sends to redo a step inside the scope.
export function scopeFixMessage(step: string, scope: ScopeFields, t: ScopeTexts): string {
  const work = scope.inside?.length ? scope.inside.join(", ") : t.anywhere;
  const leave = scope.outside?.join(", ") ?? "";
  return t.narrow(step, work, leave);
}

/// The paths a question's text mentions: a token with a slash, or a file name with a known extension.
/// Used to prefill the out-of-scope paths from the questions the person already closed.
export function pathsMentioned(texts: string[]): string[] {
  const found = texts.flatMap((text) => text.match(/[\w.-]*\/[\w./-]*|[\w-]+\.(?:rs|ts|tsx|js|md|toml|yaml|yml|json|css|html)\b/g) ?? []);
  return [...new Set(found.map((p) => p.replace(/[.,;:]+$/, "")).filter(Boolean))];
}
