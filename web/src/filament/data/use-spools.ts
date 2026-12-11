import { getShelf, getSpool, nextNumber, type Shelf, type Spool } from "./spools";
import { useLoad } from "./use-catalogue";

export const unreadSpools = "Your spools could not be read. Reload the page to try again.";

const spoolsError = (error: string | null) => (error ? unreadSpools : null);

/** Your spools, grouped by filament. */
export function useShelf() {
  const { value, error } = useLoad<Shelf>("shelf", getShelf);
  return { shelf: value, error: spoolsError(error) };
}

/** One spool; `missing` is set when no spool has the number. */
export function useSpool(number: number) {
  const { value, error } = useLoad<Spool | "missing">(
    `spool ${number}`,
    async () => (await getSpool(number)) ?? "missing",
  );
  return { spool: value === "missing" ? null : value, missing: value === "missing", error: spoolsError(error) };
}

/** The number the next spool will get, or null until it is known. */
export function useNextNumber() {
  return useLoad<number>("next number", nextNumber).value;
}
