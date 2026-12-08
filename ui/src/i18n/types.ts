import type { en } from "./en.ts";

/// The shape every catalog has: each text is a string, or a function when it carries values.
/// `en.ts` is `as const` (the source of the keys); `es.ts` is `satisfies Messages`, so a message
/// missing in one language, or left over, does not compile.
type Widen<T> = T extends string
  ? string
  : T extends (...args: infer A) => string
    ? (...args: A) => string
    : { -readonly [K in keyof T]: Widen<T[K]> };

export type Messages = Widen<typeof en>;
