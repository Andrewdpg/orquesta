import { useSyncExternalStore } from "react";
import { en } from "./en.ts";
import { es } from "./es.ts";
import type { Messages } from "./types";

export type Locale = "en" | "es";
export const LOCALES: readonly Locale[] = ["en", "es"];

const catalogs: Record<Locale, Messages> = { en, es };
const KEY = "orquesta.lang";

/// A tag as the browser writes it (`es-CO`, `en-US`): only the primary subtag counts.
export function parseLocale(tag: string | null | undefined): Locale | null {
  const primary = tag?.trim().split(/[-_.@]/)[0]?.toLowerCase();
  return LOCALES.find((l) => l === primary) ?? null;
}

/// The saved preference, else the browser's language, else English.
export function pickLocale(saved: string | null | undefined, browser: string | null | undefined): Locale {
  return parseLocale(saved) ?? parseLocale(browser) ?? "en";
}

function readSaved(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}

function browserLanguage(): string | undefined {
  return typeof navigator === "undefined" ? undefined : navigator.language;
}

let current: Locale = pickLocale(readSaved(), browserLanguage());
const listeners = new Set<() => void>();

function reflect(l: Locale): void {
  if (typeof document !== "undefined") document.documentElement.lang = l;
}
reflect(current);

export function currentLocale(): Locale {
  return current;
}

export function setLocale(l: Locale): void {
  if (l === current) return;
  current = l;
  try {
    localStorage.setItem(KEY, l);
  } catch {
    // Without storage the choice only lasts for this session.
  }
  reflect(l);
  listeners.forEach((fn) => fn());
}

function subscribe(fn: () => void): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

/// The messages of the current language, from code that is not a component (it does not re-render
/// by itself: call it while rendering, from a component that already uses `useMessages`).
export function msg(): Messages {
  return catalogs[current];
}

/// The messages of the current language; the component re-renders when the person switches it.
export function useMessages(): Messages {
  useSyncExternalStore(subscribe, currentLocale);
  return catalogs[current];
}

export function useLocale(): Locale {
  return useSyncExternalStore(subscribe, currentLocale);
}
