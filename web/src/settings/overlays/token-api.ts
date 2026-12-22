import { useMutation, useQuery } from "@tanstack/react-query";
import { refresh, workshopClient } from "../../workshop/data/query";
import { settingsRequest, signInToSettings } from "../paths";

const path = "/api/printers/overlay-tokens";
const key = ["overlay-tokens"] as const;

type Scope = {
  printer_id: string;
  label: string;
  fields: string[];
  video: boolean;
};

export type OverlayToken = Scope & { id: string; expires_at: number; revoked: boolean };
export type LinkRequest = Scope & { revision: string[]; lifetime_hours: 1 | 24 | 720 | 8760 };

async function request(url: string, options: RequestInit) {
  const response = await settingsRequest(url, { credentials: "same-origin", cache: "no-store", ...options });
  if (response.status === 401) signInToSettings();
  if (response.status === 409) throw new Error("printer_changed");
  if (!response.ok) throw new Error("Overlay request failed");
  return response;
}

async function readTokens(signal: AbortSignal): Promise<OverlayToken[]> {
  const response = await request(path, { signal });
  const { tokens } = await response.json();
  if (!Array.isArray(tokens)) throw new Error("Missing overlay tokens");
  return tokens;
}

export function useOverlayTokens() {
  return useQuery(
    { queryKey: key, queryFn: ({ signal }) => readTokens(signal), staleTime: 0, gcTime: 0 },
    workshopClient,
  );
}

export function useRevokeToken() {
  return useMutation(
    {
      mutationFn: async (id: string) => {
        const response = await request(`${path}/${encodeURIComponent(id)}`, { method: "DELETE" });
        if (response.status !== 204) throw new Error("Could not confirm revocation");
      },
      onSuccess: () => refresh(key),
    },
    workshopClient,
  );
}

export function useCreateLink(show: (id: string, token: string) => void) {
  return useMutation(
    {
      // The mutation cache must never contain the bearer token, even as a parse error.
      mutationFn: async (draft: LinkRequest) => {
        const response = await request(path, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(draft),
        });
        const result = await response.json().catch(() => null);
        if (response.status !== 201 || typeof result?.token !== "string" || !result.token) {
          throw new Error("Missing overlay link");
        }
        show(result.id, result.token);
      },
      gcTime: 0,
      onSettled: () => refresh(key),
    },
    workshopClient,
  );
}
