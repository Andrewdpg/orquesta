import { currentLocale, msg } from "../../i18n/index.ts";
import type { CheckDetail, Notice } from "../../api";
import type { Baselines, Piece, Service } from "./types";

export type PieceState = "declared" | "undeclared" | "error";

export function pieceState(p: Pick<Piece<unknown>, "value" | "error">): PieceState {
  if (p.error) return "error";
  return p.value == null ? "undeclared" : "declared";
}

/// A red result carries the command that failed as data (`check`); the sentence is built here, in the person's
/// language, and the command's output is shown separately, with its line breaks. Without `check`
/// (for example, a command that could not even be launched) the engine's text is shown as is.
export function explainReason(last: { state: string; reason: { en: string; es: string }; check?: CheckDetail | null }): {
  summary: string;
  detail: string | null;
} {
  const m = msg().preparation;
  const check = last.check;
  if (!check) return { summary: last.reason[currentLocale()], detail: null };
  const how = typeof check.exit === "object" ? m.reasonSummary.exitedWith(String(check.exit.code)) : m.reasonSummary.exitedBySignal;
  const summary = last.state === "could_not" ? m.reasonSummary.checkNotRun(check.name, how) : m.reasonSummary.checkFailed(check.name, how);
  return { summary, detail: check.tail.trimEnd() || null };
}

export type Indicator = { itemKey: string; icon: string; text: string; detail: string; broken: boolean };

/// What is missing or failing in the preparation, as small indicators for the project header.
export function preparationIndicators(
  notices: Notice[],
  last_run: { state: string; reason?: { en: string; es: string } | null; check?: CheckDetail | null } | null,
): Indicator[] {
  const m = msg().preparation;
  const out: Indicator[] = [];
  for (const a of notices) {
    if (a === "no_checks") out.push({ itemKey: "checks", icon: "○", text: m.indicator.noChecks, detail: m.notice.no_checks, broken: false });
    else out.push({ itemKey: "environment", icon: "○", text: m.indicator.noEnvironment, detail: m.notice.no_dockerfile, broken: false });
  }
  if (last_run && last_run.state !== "pass") {
    const text = last_run.state === "could_not" ? m.indicator.couldNotRun : m.indicator.failing;
    out.push({ itemKey: "test", icon: "●", text, detail: last_run.reason ? explainReason({ ...last_run, reason: last_run.reason }).summary : text, broken: true });
  }
  return out;
}

export function lineDifference(isDeclared: string | null | undefined, proposed: string | null | undefined): string[] {
  const a = (isDeclared ?? "").replace(/\n$/, "");
  const b = (proposed ?? "").replace(/\n$/, "");
  if (a === b) return [];
  const oldOnes = a === "" ? [] : a.split(/\r?\n/);
  const newOnes = b === "" ? [] : b.split(/\r?\n/);
  const out: string[] = [];
  for (let i = 0; i < Math.max(oldOnes.length, newOnes.length); i += 1) {
    if (oldOnes[i] === newOnes[i]) continue;
    if (oldOnes[i] !== undefined) out.push(`- ${oldOnes[i]}`);
    if (newOnes[i] !== undefined) out.push(`+ ${newOnes[i]}`);
  }
  return out;
}

function show(v: unknown): string {
  const m = msg().preparation;
  if (v == null || v === "") return m.emptyValue;
  if (Array.isArray(v)) {
    if (!v.length) return m.emptyValue;
    return v.map((x) => (typeof x === "string" ? x : JSON.stringify(x))).join(", ");
  }
  return String(v);
}

function files(s: Service): string[] {
  return s.files.map((a) => `${a.from} → ${a.to}`);
}

type FieldKey = "image" | "command" | "port" | "environment" | "files" | "restore" | "checks" | "guidelines" | "attempts";

const FIELDS: { itemKey: keyof Service; labelKey: FieldKey }[] = [
  { itemKey: "image", labelKey: "image" },
  { itemKey: "command", labelKey: "command" },
  { itemKey: "port", labelKey: "port" },
  { itemKey: "environment", labelKey: "environment" },
  { itemKey: "files", labelKey: "files" },
  { itemKey: "restore", labelKey: "restore" },
];

/// The difference from what is declared, service by service and field by field.
export function servicesDifferences(
  declaredItems: Service[] | null | undefined,
  proposedItems: Service[] | null | undefined,
): string[] {
  const m = msg().preparation;
  const before = declaredItems ?? [];
  const after = proposedItems ?? [];
  const names = new Set([...before.map((s) => s.name), ...after.map((s) => s.name)]);
  const out: string[] = [];
  for (const name of names) {
    const a = before.find((s) => s.name === name);
    const b = after.find((s) => s.name === name);
    if (!a) {
      out.push(m.changes.serviceAdded(name));
      continue;
    }
    if (!b) {
      out.push(m.changes.serviceRemoved(name));
      continue;
    }
    for (const { itemKey, labelKey } of FIELDS) {
      const valueA = itemKey === "files" ? files(a) : a[itemKey];
      const valueB = itemKey === "files" ? files(b) : b[itemKey];
      if (JSON.stringify(valueA) !== JSON.stringify(valueB)) {
        out.push(m.changes.serviceField(name, m.fields[labelKey], show(valueA), show(valueB)));
      }
    }
  }
  return out;
}

function checkList(ready: { name: string; command: string }[]): string[] {
  return ready.map((c) => `${c.name}: ${c.command}`);
}

export function baselinesDifferences(declaredOnes: Baselines | null | undefined, proposals: Baselines | null | undefined): string[] {
  const m = msg().preparation;
  const a = declaredOnes;
  const b = proposals;
  if (!a && !b) return [];
  const isEmpty: Baselines = { environment: [], checks: [], guidelines: [], attempts: 3 };
  const before = a ?? isEmpty;
  const after = b ?? isEmpty;
  const out: string[] = [];
  const pairs: { labelKey: FieldKey; valueA: unknown; valueB: unknown }[] = [
    { labelKey: "environment", valueA: checkList(before.environment), valueB: checkList(after.environment) },
    { labelKey: "checks", valueA: checkList(before.checks), valueB: checkList(after.checks) },
    { labelKey: "guidelines", valueA: before.guidelines, valueB: after.guidelines },
    { labelKey: "attempts", valueA: before.attempts, valueB: after.attempts },
  ];
  for (const p of pairs) {
    if (JSON.stringify(p.valueA) !== JSON.stringify(p.valueB)) {
      out.push(m.changes.baselineField(m.fields[p.labelKey], show(p.valueA), show(p.valueB)));
    }
  }
  return out;
}
