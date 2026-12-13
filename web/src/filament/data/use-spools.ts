import { useState } from "react";
import { getShelf, getSpool, nextNumber, type Shelf, type Spool } from "./spools";
import { useLoad } from "./use-catalog";

export const unreadSpools = "Your spools could not be read. Reload the page to try again.";

const spoolsError = (error: string | null) => (error ? unreadSpools : null);

/** Your spools, grouped by filament; read again when `revision` changes. */
export function useShelf(revision = 0) {
  const { value, error } = useLoad<Shelf>(`shelf ${revision}`, getShelf);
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
  if (shown?.number !== answer.number) return answer;
  const order =
    answer.history.length - shown.history.length ||
    answer.drying.length - shown.drying.length ||
    lastDryingChange(answer) - lastDryingChange(shown);
  return order < 0 ? shown : answer;
}

/**
 * One spool; `missing` is set when no spool has the number. `replace` shows the spool a change
 * answered with, without reading it again, unless a later change is already showing.
 */
export function useSpool(number: number) {
  const { value, error } = useLoad<Spool | "missing">(
    `spool ${number}`,
    async () => (await getSpool(number)) ?? "missing",
  );
  const [changed, setChanged] = useState<Spool | null>(null);
  const latest = changed?.number === number ? changed : null;
  const loaded = value === "missing" ? null : value;
  const replace = (answer: Spool) => setChanged((current) => newer(current ?? loaded, answer));
  return {
    spool: latest ?? loaded,
    missing: !latest && value === "missing",
    error: spoolsError(error),
    replace,
  };
}

/** The number the next spool will get, or null until it is known. */
export function useNextNumber() {
  return useLoad<number>("next number", nextNumber).value;
}
