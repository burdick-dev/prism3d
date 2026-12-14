import { keys, queryClient, useRead } from "./query";
import { getShelf, getSpool, type Shelf, type Spool } from "./spools";

export const unreadSpools = "Your spools could not be read. Reload the page to try again.";

const spoolsError = (error: string | null) => (error ? unreadSpools : null);

/** Your spools, grouped by filament; read on every visit, showing the last answer meanwhile. */
export function useShelf() {
  const { value, error } = useRead<Shelf>(keys.shelf, getShelf);
  return { shelf: value, error: spoolsError(error) };
}

/** When any of the spool's drying runs was last recorded or corrected, or 0 for none. */
const lastDryingChange = (spool: Spool) => Math.max(0, ...spool.drying.map((run) => Date.parse(run.updated_at)));

/**
 * The newer of two answers for one spool. A later read is never behind an earlier one on any of
 * these: its history (every change adds to it, nothing takes from it), its drying runs (never taken
 * away), and when a run was last corrected (a correction adds neither). So an answer behind on the
 * first of them that differs was overtaken by one shown already. On a tie the answer is shown.
 */
export function newer(shown: Spool | null, answer: Spool): Spool {
  if (shown?.code !== answer.code) return answer;
  const order =
    answer.history.length - shown.history.length ||
    answer.drying.length - shown.drying.length ||
    lastDryingChange(answer) - lastDryingChange(shown);
  return order < 0 ? shown : answer;
}

type SpoolAnswer = Spool | "missing";

/** `newer` for a spool page's answers, where "missing" means no spool has the code. */
const newerAnswer = (shown: SpoolAnswer, answer: SpoolAnswer): SpoolAnswer =>
  shown === "missing" || answer === "missing" ? answer : newer(shown, answer);

/**
 * One spool; `missing` is set when no spool has the code. `replace` shows the spool a change
 * answered with, without reading it again. A read or a change that comes after a later change is
 * showing does not take its place.
 */
export function useSpool(code: string) {
  const key = keys.spool(code);
  const { value, error } = useRead<SpoolAnswer>(key, async () => (await getSpool(code)) ?? "missing", {
    merge: newerAnswer,
  });
  const replace = (answer: Spool) =>
    queryClient.setQueryData<SpoolAnswer>(key, (shown) => (shown === undefined ? answer : newerAnswer(shown, answer)));
  return {
    spool: value === "missing" ? null : value,
    missing: value === "missing",
    error: spoolsError(error),
    replace,
  };
}
