import { useState } from "react";
import { getShelf, getSpool, nextNumber, type Shelf, type Spool } from "./spools";
import { useLoad } from "./use-catalog";

export const unreadSpools = "Your spools could not be read. Reload the page to try again.";

const spoolsError = (error: string | null) => (error ? unreadSpools : null);

/** Your spools, grouped by filament. */
export function useShelf() {
  const { value, error } = useLoad<Shelf>("shelf", getShelf);
  return { shelf: value, error: spoolsError(error) };
}

/**
 * The newer of two answers for one spool. Every change adds to a spool's history and nothing takes
 * from it, so an answer with a shorter history was overtaken by one shown already. A drying run
 * adds no history but is never taken away either, so with the same history, fewer runs is older.
 */
export function newer(shown: Spool | null, answer: Spool): Spool {
  if (shown?.number !== answer.number) return answer;
  const order = answer.history.length - shown.history.length || answer.drying.length - shown.drying.length;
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
