import { useQuery } from "@tanstack/react-query";
import { workshopClient } from "./query";

export const fleetLayouts = { cards: "Cards", compact: "Compact" } as const;
export type FleetLayout = keyof typeof fleetLayouts;

const path = "/api/printers/display-preference";
const key = ["fleet-display-preference"] as const;

async function read(signal: AbortSignal): Promise<FleetLayout | null> {
  const response = await fetch(path, { credentials: "same-origin", signal });
  // An open workshop still offers both views to guests. A partial upgrade may not expose the preference yet.
  if (response.status === 401 || response.status === 404) return null;
  if (!response.ok) throw new Error("Could not read the default view");
  const { default_view } = await response.json();
  if (default_view !== "cards" && default_view !== "compact") throw new Error("Unknown default view");
  return default_view;
}

export function useFleetPreference() {
  return useQuery(
    { queryKey: key, queryFn: ({ signal }) => read(signal), staleTime: Infinity, gcTime: 0 },
    workshopClient,
  );
}

export async function saveFleetPreference(defaultView: FleetLayout) {
  const response = await fetch(path, {
    method: "PUT",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ default_view: defaultView }),
  });
  if (!response.ok) throw new Error("Could not save the default view");
  workshopClient.setQueryData(key, defaultView);
}
