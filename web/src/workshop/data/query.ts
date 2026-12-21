import { QueryClient, type QueryKey } from "@tanstack/react-query";
import type { Printer } from "./printers";

/**
 * The workshop's one store of server answers (ADR 0020). The change stream (`changes.ts`) keeps
 * them current: it puts each changed printer straight into the list, and has an open graph read
 * again when its printer has a new sample. While the stream is down, the list and the open graphs
 * read again on a timer, as they did before the stream. A failed read is not tried again.
 */
let streaming = false;

/** Says whether the change stream is open now; `changes.ts` keeps it. */
export const streamIs = (open: boolean) => {
  streaming = open;
};

/** How often an answer is read again, or `false` while the stream keeps it current. */
export const pollEvery = (every: number) => () => (streaming ? false : every);

export const workshopClient = new QueryClient({
  defaultOptions: { queries: { retry: false, staleTime: () => (streaming ? Number.POSITIVE_INFINITY : 0) } },
});

export const keys = {
  printers: ["printers"],
  history: (printerId: string) => ["history", printerId],
  holders: ["manual-holder"],
} as const;

/** A failed refetch can retain old data, which is not a current fleet snapshot. */
export function successfulPrinterList(): Printer[] | undefined {
  const fleet = workshopClient.getQueryState<Printer[]>(keys.printers);
  return fleet?.status === "success" ? fleet.data : undefined;
}

/**
 * Reads an answer again now, after a change this page made. A read still on its way is stopped and
 * started again: it may have been answered before the change.
 */
export async function refresh(key: QueryKey) {
  await workshopClient.cancelQueries({ queryKey: key });
  await workshopClient.invalidateQueries({ queryKey: key });
}
