import { useState } from "react";
import { getShelf, getSpool, nextNumber, type Shelf, type Spool } from "./spools";
import { useLoad } from "./use-catalogue";

export const unreadSpools = "Your spools could not be read. Reload the page to try again.";

const spoolsError = (error: string | null) => (error ? unreadSpools : null);

/** Your spools, grouped by filament. */
export function useShelf() {
  const { value, error } = useLoad<Shelf>("shelf", getShelf);
  return { shelf: value, error: spoolsError(error) };
}

/**
 * One spool; `missing` is set when no spool has the number. `replace` shows the spool a change
 * answered with, without reading it again.
 */
export function useSpool(number: number) {
  const { value, error } = useLoad<Spool | "missing">(
    `spool ${number}`,
    async () => (await getSpool(number)) ?? "missing",
  );
  const [changed, setChanged] = useState<Spool | null>(null);
  const latest = changed?.number === number ? changed : null;
  return {
    spool: latest ?? (value === "missing" ? null : value),
    missing: !latest && value === "missing",
    error: spoolsError(error),
    replace: setChanged,
  };
}

/** The number the next spool will get, or null until it is known. */
export function useNextNumber() {
  return useLoad<number>("next number", nextNumber).value;
}
