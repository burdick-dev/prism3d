import { QueryClient, type QueryKey } from "@tanstack/react-query";

/** Only the legacy Settings components use this cache. Published apps use the document runtime. */
export const workshopClient = new QueryClient({
  defaultOptions: { queries: { retry: false } },
});

/**
 * Reads an answer again now, after a change this page made. A read still on its way is stopped and
 * started again: it may have been answered before the change.
 */
export async function refresh(key: QueryKey) {
  await workshopClient.cancelQueries({ queryKey: key });
  await workshopClient.invalidateQueries({ queryKey: key });
}
