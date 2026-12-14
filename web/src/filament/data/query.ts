import { QueryClient, type QueryKey, useQuery } from "@tanstack/react-query";
import { SignedOut } from "./catalog";

/**
 * The filament app's one store of server answers (ADR 0020). Every read goes through it, so coming
 * back to a page draws its last answer at once while a fresh one is read.
 *
 * Until the change stream is built, no answer counts as fresh: each page reads again when it opens,
 * as it did before, and the cached answer only fills the wait. A failed read is not tried again.
 */
export const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: false, staleTime: 0, gcTime: 30 * 60_000 },
  },
});

/** The keys of the answers more than one page reads; a change marks these old. */
export const keys = {
  shelf: ["shelf"],
  usedUp: ["used up"],
  spool: (code: string) => ["spool", code],
  places: ["places"],
  place: (id: string) => ["place", id],
  reusableSpools: ["reusable spools"],
  suggestions: ["suggestions"],
  catalog: ["catalog"],
} as const;

/** Marks an answer old; a page showing it reads it again, and any other page does when it opens. */
export const refresh = (key: QueryKey) => queryClient.invalidateQueries({ queryKey: key });

export const unread = "The filament catalog could not be read. Reload the page to try again.";

/**
 * The answer under `key`, read with `read`. `value` is the last answer, kept while a newer one is
 * read and when reading it again fails; `error` is set when the latest read failed. A read that
 * failed because you are signed out sets no error: the sign-in page is on its way.
 */
export function useRead<T>(key: QueryKey, read: () => Promise<T>, options: { merge?: (old: T, next: T) => T } = {}) {
  const query = useQuery<T>(
    {
      queryKey: key,
      queryFn: read,
      ...(options.merge
        ? { structuralSharing: (old, next) => (old === undefined ? next : options.merge?.(old as T, next as T)) }
        : {}),
    },
    queryClient,
  );
  const error = query.error && !(query.error instanceof SignedOut) ? unread : null;
  return { value: query.data ?? null, error };
}
