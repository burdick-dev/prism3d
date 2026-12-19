import { QueryClient, type QueryKey, useQuery } from "@tanstack/react-query";
import { useId } from "react";
import { SignedOut } from "./catalog";

/**
 * The filament app's one store of server answers (ADR 0020). Every read goes through it, so coming
 * back to a page draws its last answer at once while a fresh one is read.
 *
 * While the change stream is open (`changes.ts`), an answer stays fresh for five minutes, or until
 * the stream says it changed: coming back to a page reads nothing. While the stream is down no
 * answer is fresh, so each page reads again when it opens and the cached answer only fills the
 * wait. A failed read is not tried again.
 */
let streaming = false;

/** Says whether the change stream is open now; `changes.ts` keeps it. */
export const streamIs = (open: boolean) => {
  streaming = open;
};

const FRESH_WHILE_STREAMING = 5 * 60_000;

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: false, staleTime: () => (streaming ? FRESH_WHILE_STREAMING : 0), gcTime: 30 * 60_000 },
  },
});

/** The keys of the answers more than one page reads; a change marks these old. */
export const keys = {
  shelf: ["shelf"],
  usedUp: ["used up"],
  onOrder: ["on order"],
  spool: (code: string) => ["spool", code],
  places: ["places"],
  place: (id: string) => ["place", id],
  reusableSpools: ["reusable spools"],
  suggestions: ["suggestions"],
  catalog: ["catalog"],
} as const;

/**
 * Marks an answer old after a change; a page showing it reads it again, and any other page does when
 * it opens. A read still on its way is stopped and started again: it may have been answered before
 * the change, and marking it old alone would let it finish (ADR 0020).
 */
export async function refresh(key: QueryKey) {
  await queryClient.cancelQueries({ queryKey: key });
  await queryClient.invalidateQueries({ queryKey: key });
}

export const unread = "The filament catalog could not be read. Reload the page to try again.";

type ReadOptions<T> = { merge?: (old: T, next: T) => T; fresh?: boolean };

/** A fresh read's own key and short life, so no other visit shares it. */
const freshOptions = (key: QueryKey, visit: string) => ({ queryKey: [...key, visit], gcTime: 0 });

/** Keeps `merge`'s choice of two answers; the first answer is kept as it is. */
const mergeOptions = <T>(merge: (old: T, next: T) => T) => ({
  structuralSharing: (old: unknown, next: unknown) => (old === undefined ? next : merge(old as T, next as T)),
});

/** The words for a failed read; none when you are signed out. */
const errorOf = (error: Error | null) => (error && !(error instanceof SignedOut) ? unread : null);

/**
 * The answer under `key`, read with `read`. `value` is the last answer, kept while a newer one is
 * read and when reading it again fails; `error` is set when the latest read failed. A read that
 * failed because you are signed out sets no error: the sign-in page is on its way.
 *
 * With `fresh`, each visit reads for itself and keeps nothing after it: `value` stays null until
 * that read answers, and when it fails. It is for a form whose fields start from the answer, which
 * must start neither from an old answer nor from a read an earlier visit began.
 */
export function useRead<T>(key: QueryKey, read: () => Promise<T>, options: ReadOptions<T> = {}) {
  const visit = useId();
  const query = useQuery<T>(
    {
      queryKey: key,
      queryFn: read,
      ...(options.fresh ? freshOptions(key, visit) : {}),
      ...(options.merge ? mergeOptions(options.merge) : {}),
    },
    queryClient,
  );
  const shown = !options.fresh || query.isSuccess;
  return { value: shown ? (query.data ?? null) : null, error: errorOf(query.error) };
}
