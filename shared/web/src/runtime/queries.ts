import { matchQuery, type QueryClient, type QueryFilters, QueryObserver } from "@tanstack/query-core";
import type { ReadValue, RequestContext, Resource, ResourceKey } from "./contracts";

export const ownerKey = (owner: string, key: ResourceKey) => [owner, ...key];

export function affected(
  owner: string,
  keys: readonly ResourceKey[],
  exact: readonly ResourceKey[] = [],
): QueryFilters {
  const filters = [
    ...keys.map((key) => ({ queryKey: ownerKey(owner, key) })),
    ...exact.map((key) => ({ queryKey: ownerKey(owner, key), exact: true })),
  ];
  return {
    queryKey: [owner],
    predicate: (query) => filters.some((filter) => matchQuery(filter, query)),
  };
}

export function refresh(client: QueryClient, filters: QueryFilters) {
  // Both operations change the cache synchronously. Don't yield between cancel and invalidate:
  // a later notice could otherwise leave the very first (no-data) fetch running.
  void client.cancelQueries(filters);
  void client.invalidateQueries(filters);
}

export function sameValue<T>(previous: ReadValue<T> | undefined, next: ReadValue<T>) {
  if (previous?.status !== next.status) return false;
  if (next.status === "ready") return previous.status === "ready" && Object.is(previous.data, next.data);
  if (next.status === "failed") {
    return previous.status === "failed" && Object.is(previous.data, next.data) && previous.error === next.error;
  }
  return true;
}

/** Fetch metadata is deliberately not an observable value. Query Core retains equal data by reference. */
export function observe<T>(
  client: QueryClient,
  resource: Resource<T>,
  context: (signal: AbortSignal) => RequestContext,
  disconnected: () => boolean,
  publish: (value: ReadValue<T>) => void,
) {
  const observer = new QueryObserver(client, {
    queryKey: ownerKey(resource.owner.id, resource.key),
    queryFn: ({ signal }) => resource.read(context(signal)),
    staleTime: () => (disconnected() ? 0 : (resource.staleTime ?? 5 * 60_000)),
    refetchInterval: () => (disconnected() ? (resource.pollWhileDisconnected ?? false) : false),
  });
  function update() {
    const { error, data } = observer.getCurrentResult();
    const next: ReadValue<T> =
      error !== null
        ? { status: "failed", error, data }
        : data === undefined
          ? { status: "loading" }
          : { status: "ready", data };
    publish(next);
  }
  let started = false;
  const stop = observer.subscribe(() => {
    if (started) update();
  });
  return {
    start: () => {
      started = true;
      update();
    },
    stop,
    retry: () => {
      void observer.refetch({ cancelRefetch: false });
    },
  };
}
