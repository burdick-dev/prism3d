import { useMutation, useQuery } from "@tanstack/react-query";
import { refresh, workshopClient } from "./legacy-printers/query";
import { signInToSettings } from "./paths";

export const thresholds = {
  acceptance: "Printer acceptance",
  first_flow: "First filament flow (default)",
  completion: "Successful completion",
};
export type Threshold = keyof typeof thresholds;
type Policy = { threshold: Threshold; revision: string };

const path = "/api/printers/recording-policy";
const key = ["recording-policy"] as const;
const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;

async function policyFrom(response: Response): Promise<Policy | null> {
  if (response.status === 401) signInToSettings();
  if ([401, 403, 404].includes(response.status)) return null;
  if (!response.ok) throw new Error("Recording policy request failed");
  const { threshold, revision } = await response.json();
  if (typeof threshold !== "string" || !Object.hasOwn(thresholds, threshold)) throw new Error("Unknown threshold");
  if (typeof revision !== "string" || !uuid.test(revision)) throw new Error("Invalid policy revision");
  return { threshold: threshold as Threshold, revision };
}

async function savePolicy(policy: Policy) {
  const response = await fetch(path, {
    method: "PUT",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(policy),
  });
  if (response.status === 409) {
    // Reload the workshop's choice but never replay the edit against a newer revision.
    await refresh(key);
    return "changed";
  }
  workshopClient.setQueryData(key, await policyFrom(response));
  return "saved";
}

export function useRecordingPolicy() {
  const policy = useQuery(
    {
      queryKey: key,
      queryFn: async ({ signal }) =>
        policyFrom(await fetch(path, { credentials: "same-origin", cache: "no-store", signal })),
      staleTime: Infinity,
      gcTime: 0,
    },
    workshopClient,
  );
  const save = useMutation({ mutationFn: savePolicy }, workshopClient);
  return { policy, save };
}
