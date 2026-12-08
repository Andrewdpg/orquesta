export type Theme = "light" | "dark" | "system";

const KEY = "orquesta.tema";
const DARK_QUERY = "(prefers-color-scheme: dark)";

export function effectiveTheme(t: Theme, systemDark: boolean): "light" | "dark" {
  if (t === "system") return systemDark ? "dark" : "light";
  return t;
}

export function readTheme(): Theme {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "light" || v === "dark" || v === "system") return v;
  } catch {
// localStorage blocked: follow the system
  }
  return "system";
}

export function saveTheme(t: Theme): void {
  try {
    localStorage.setItem(KEY, t);
  } catch {
// without storage the theme lasts only for this session
  }
}

let listener: { mq: MediaQueryList; fn: () => void } | null = null;

export function applyTheme(t: Theme): void {
  if (listener) listener.mq.removeEventListener("change", listener.fn);
  listener = null;
  const mq = window.matchMedia(DARK_QUERY);
  const put = () => {
    document.documentElement.dataset.theme = effectiveTheme(t, mq.matches);
  };
  put();
  if (t === "system") {
    mq.addEventListener("change", put);
    listener = { mq, fn: put };
  }
}
