import { keys, queryClient, useRead } from "./query";
import { getShelf, getSpool, type Shelf, type Spool } from "./spools";

export const unreadSpools = "Your spools could not be read. Reload the page to try again.";

const spoolsError = (error: string | null) => (error ? unreadSpools : null);

/** Your spools, grouped by filament; read on every visit, showing the last answer meanwhile. */
export function useShelf() {
  const { value, error } = useRead<Shelf>(keys.shelf, getShelf);
  return { shelf: value, error: spoolsError(error) };
}

/** Only manual and AMS runs are permanent. A session correction can remove any or all automatic visits. */
function permanentRuns(spool: Spool) {
  const runs = spool.drying.filter((run) => !run.automatic_session_id);
  return { count: runs.length, latest: Math.max(0, ...runs.map((run) => Date.parse(run.updated_at))) };
}

/**
 * The newer of two answers for one spool. A later read is never behind an earlier one on any of
 * these: its history, its permanent drying runs, and when a permanent run was last corrected
 * (a correction adds neither). So an answer behind on the
 * first of them that differs was overtaken by one shown already. On a tie, accept the incoming
 * snapshot, including replacements and deletions of automatic visits.
 */
export function newer(shown: Spool | null, answer: Spool): Spool {
  if (shown?.code !== answer.code) return answer;
  const before = permanentRuns(shown);
  const next = permanentRuns(answer);
  const order =
    answer.history.length - shown.history.length || next.count - before.count || next.latest - before.latest;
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
