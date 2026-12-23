import { skipToken, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useId } from "react";
import type { ProjectFile } from "./file-api";
import { isNonEmptyString, LibraryReadError, projectApi } from "./library-api";
import { saveTimeoutMs } from "./upload";

export type FileKind = ProjectFile["kind"];
export const kinds = {
  source: "Source (CAD)",
  exchange: "Exchange (STEP, IGES)",
  mesh: "Mesh (STL, OBJ)",
  print: "Print (3MF)",
  sliced: "Sliced (G-code)",
  document: "Document",
  image: "Image",
  other: "Other",
} satisfies Record<FileKind, string>;
export const captures = {
  manual: "Manual review",
  every: "Every settled edit",
  session: "After a quiet period",
  scheduled: "At a scheduled interval",
};
export const retentions = {
  all: "Keep all revisions",
  last: "Keep the last N revisions",
  days: "Keep the last N days",
  progressive: "Progressive",
};
export const displays = { individual: "Individual revisions", sessions: "Group by session" };

export type Policy = {
  capture: keyof typeof captures;
  minutes: number;
  retention: keyof typeof retentions;
  amount: number;
  presentation: keyof typeof displays;
};

type Source = "default" | "workshop" | "location" | "project";
type Policies = { revision: string; policies: Record<FileKind, { source: Source; policy: Policy }> };
type Change = { revision: string; kind: FileKind; policy: Policy | null };
export type PolicyTarget = { scope: "workshop" } | { scope: "location" | "project"; id: string };

export const limits = { minutes: 1440, amount: 10000 };

export function validNumber(field: keyof typeof limits, value: number) {
  return Number.isInteger(value) && value >= 1 && value <= limits[field];
}

export function policyProblem(policy: Policy | undefined) {
  if (!policy) return;
  const { minutes, amount } = policy;
  if (!validNumber("minutes", minutes)) {
    return { code: "minutes_out_of_range", message: `Minutes must be a whole number from 1 to ${limits.minutes}.` };
  }
  if (!validNumber("amount", amount)) {
    return { code: "amount_out_of_range", message: `Amount must be a whole number from 1 to ${limits.amount}.` };
  }
  return undefined;
}

function validEntry(entry: Policies["policies"][FileKind]) {
  if (!entry?.policy || !["default", "workshop", "location", "project"].includes(entry.source)) return false;
  const policy = entry.policy;
  return (
    Object.hasOwn(captures, policy.capture) &&
    Object.hasOwn(retentions, policy.retention) &&
    Object.hasOwn(displays, policy.presentation) &&
    !policyProblem(policy)
  );
}

async function request(path: string, options: RequestInit): Promise<Policies> {
  const response = await fetch(path, options);
  if (response.status !== 200) throw new LibraryReadError(response.status);
  const data: Policies = await response.json();
  if (
    !isNonEmptyString(data?.revision) ||
    !Object.keys(kinds).every((kind) => validEntry(data.policies?.[kind as FileKind]))
  ) {
    throw new Error("Invalid revision policies.");
  }
  return data;
}

function policyPath(target: PolicyTarget) {
  if (target.scope === "project") return `${projectApi(target.id)}/revision-policies`;
  const root = "/api/projects/revision-policies";
  return target.scope === "location" ? `${root}/locations/${encodeURIComponent(target.id)}` : root;
}

export function useRevisionPolicies(target: PolicyTarget | null) {
  const client = useQueryClient();
  const path = target && policyPath(target);
  // A late save from a closed editor must not advance a new draft's revision.
  const queryKey = ["revision-policies", path, useId()];
  const query = useQuery({
    queryKey,
    queryFn: path ? ({ signal }) => request(path, { signal }) : skipToken,
    // Edit the exact snapshot shown, even when returning from another tab.
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    networkMode: "always",
    gcTime: 0,
  });
  const save = useMutation({
    networkMode: "always",
    mutationFn: (change: Change) => {
      if (!path) throw new Error("Choose a policy target before saving.");
      return request(path, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(change),
        signal: AbortSignal.timeout(saveTimeoutMs),
      });
    },
    onSuccess: (saved) => client.setQueryData(queryKey, saved),
  });
  return { query, save };
}
