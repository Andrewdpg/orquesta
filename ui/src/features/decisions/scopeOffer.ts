import type { Decision } from "../../api";

/// What the offer reads of a job's scope: only its paths in and out.
export type ScopeLike = { inside?: string[]; outside?: string[] };

/// The offer applies when the person already closed two or more questions as out of scope and the job
/// still has no paths in or out: those answers are a scope nobody has written down yet.
export function shouldOfferScope(questions: Decision[], scope: ScopeLike): boolean {
  const closed = questions.filter((q) => q.mark === "out_of_scope").length;
  return closed >= 2 && !scope.inside?.length && !scope.outside?.length;
}

/// The open questions that name one of the out-of-scope paths, in full or by its last segment.
export function candidates(openQuestions: Decision[], outsidePaths: string[]): Decision[] {
  // ponytail: plain substring match; one-letter needles would match almost anything, so they are skipped.
  const needles = outsidePaths
    .flatMap((p) => {
      const full = p.trim().replace(/\/+$/, "").toLowerCase();
      return [full, full.split("/").pop() ?? ""];
    })
    .filter((n) => n.length >= 2);
  if (!needles.length) return [];
  return openQuestions.filter(
    (q) =>
      q.mark === "open" &&
      [q.question, q.depends].some((text) => {
        const t = text.toLowerCase();
        return needles.some((n) => t.includes(n));
      }),
  );
}
