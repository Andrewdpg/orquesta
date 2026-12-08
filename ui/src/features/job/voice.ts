import type { Lock, Stage, Pending } from "../../api";
import { howLongAgo } from "../home/order.ts";
import { msg } from "../../i18n/index.ts";

// The stable names of the pending actions (`Pending.action` in the contract).
export const ACTIONS = [
  "review", "fix", "continue", "approve_combination", "approve_output", "approve_job", "save_preparation",
  "run", "check", "pause", "close", "resume", "reject_combination", "reject_output",
  "decide", "decide_answer", "decide_delegate", "decide_research", "decide_block", "decide_assumption",
  "catch_up",
] as const;
type Name = (typeof ACTIONS)[number];

const isName = (a: string): a is Name => (ACTIONS as readonly string[]).includes(a);

export function consequence(action: string): string {
  return isName(action) ? msg().job.consequences[action] : "";
}

type LockWords = { what: string; launched: string };

/// What runs while the job holds the lock, said in the person's own words.
export function lockPhrase(c: Lock, nowSeconds: number): string {
  const m = msg().job;
  const words = (m.lockStep as Record<string, LockWords | undefined>)[c.step] ?? m.lockStep.other;
  const from = c.origin === "ui" ? m.fromPage : m.fromTerminal;
  return m.lockPhrase(words.what, words.launched, from, howLongAgo(c.from, nowSeconds));
}

/// The clarification that goes with a correction, where Continue is not a legal exit.
export function cannotContinueNotice(action: string): string | null {
  return action === "fix" ? msg().job.cannotContinue : null;
}

export function pendingPhrase(p: Pending): { phrase: string; verb: string; broken: boolean } {
  const m = msg().job;
  const broken = p.stage === "halted";
  if (!isName(p.action)) return { phrase: m.unknownPending, verb: m.view, broken };
  const seeWhy = p.action === "run" && broken;
  return {
    phrase: seeWhy ? m.runBroken : m.phrases[p.action],
    verb: seeWhy ? m.seeWhy : m.verbs[p.action],
    broken,
  };
}

export function greeting(hourText: number): string {
  const m = msg().job;
  if (hourText >= 5 && hourText <= 11) return m.morning;
  if (hourText >= 12 && hourText <= 19) return m.afternoon;
  return m.evening;
}

export function homeSummary(waitingOnes: number, running: number): string {
  const m = msg().job;
  const a = waitingOnes === 0 ? m.nothingWaiting : m.waitingSummary(waitingOnes);
  const b = running === 0 ? m.nothingRunning : m.runningSummary(running);
  return `${a} ${b}`;
}

export const stageLabel = (e: Stage): string => msg().job.stage[e];

/// A task's state comes from what it awaits from the person, not from the stage: a `corrida` task with
/// an unapplied review is not "ready to approve". Without a pending item, the stage remains.
export function jobState(stage: Stage, action?: string): string {
  const m = msg().job;
  return (action && isName(action) && (m.jobStates as Partial<Record<Name, string>>)[action]) || m.stage[stage];
}

export const verb = (action: string): string => (isName(action) ? msg().job.verbs[action] : msg().job.view);

const FAMILIES = ["opus", "sonnet", "haiku", "fable"];

/// "claude-sonnet-5-5" is read as "Claude Sonnet"; a model from another provider only loses its prefix.
export function humanModel(model: string): string {
  const family = FAMILIES.find((f) => model.toLowerCase().includes(f));
  if (family) return `Claude ${family[0].toUpperCase()}${family.slice(1)}`;
  return model.split("/").at(-1) ?? model;
}
