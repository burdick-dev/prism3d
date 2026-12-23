import { useQuery } from "@tanstack/react-query";
import { workshopClient } from "./query";

export const fleetLayouts = { cards: "Cards", compact: "Compact", cameras: "Cameras" } as const;
export type FleetLayout = keyof typeof fleetLayouts;
export type FleetPreference = { layout: FleetLayout; profileScope: string };

const path = "/api/printers/display-preference";
const key = ["fleet-display-preference"] as const;
const unavailable = new Set([401, 404]);

function defaultView(value: unknown): FleetLayout {
  if (value === "cards" || value === "compact" || value === "cameras") return value;
  throw new Error("Unknown default view");
}

function profileScope(value: unknown): string {
  if (typeof value === "string" && value !== "") return value;
  throw new Error("Missing fleet preference scope");
}

async function read(signal: AbortSignal): Promise<FleetPreference | null> {
  const response = await fetch(path, { credentials: "same-origin", signal });
  // An open workshop still offers all views to guests. A partial upgrade may not expose the preference yet.
  if (unavailable.has(response.status)) return null;
  if (!response.ok) throw new Error("Could not read the default view");
  const { default_view, profile_scope } = await response.json();
  return { layout: defaultView(default_view), profileScope: profileScope(profile_scope) };
}

export function useFleetPreference() {
  return useQuery(
    { queryKey: key, queryFn: ({ signal }) => read(signal), staleTime: Infinity, gcTime: 0 },
    workshopClient,
  );
}

export async function saveFleetPreference(preference: FleetPreference): Promise<"saved" | "profile-changed"> {
  const response = await fetch(path, {
    method: "PUT",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ default_view: preference.layout, profile_scope: preference.profileScope }),
  });
  if (response.status === 412 || response.status === 401) return "profile-changed";
  if (!response.ok) throw new Error("Could not save the default view");
  workshopClient.setQueryData(key, preference);
  return "saved";
}
