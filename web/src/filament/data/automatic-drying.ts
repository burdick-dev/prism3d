import { useMutation } from "@tanstack/react-query";
import { read } from "./catalog";
import { affected } from "./changes";
import { keys, queryClient, refresh, useRead } from "./query";
import { submit } from "./request";

export type Detection = { start_watts: number; standby_watts: number; start_seconds: number; stop_seconds: number };
export type Visit = { code: string; started_at: string; ended_at: string | null };
export type Session = {
  id: string;
  revision: string;
  status: "active" | "review" | "recorded";
  reason: "interrupted" | "unassigned" | null;
  started_at: string;
  ended_at: string | null;
  detected_start: string;
  detected_end: string | null;
  last_reading: string;
  corrected: boolean;
  watts: number | null;
  peak_watts: number;
  energy_kwh: number | null;
  spools: Visit[];
};
export type Dryer = {
  power_linked: boolean;
  meter_name: string | null;
  config: Detection | null;
  sessions: Session[];
};
export type Correction = { started_at: string; ended_at: string; spools: (Visit & { ended_at: string })[] };

const path = (code: string) => `/api/filament/automatic-drying/${encodeURIComponent(code)}`;
// A places event for this dryer also invalidates its detector, including when its first read is in flight.
const key = (code: string) => [...keys.place(code), "automatic-drying"];

export function useDryer(code: string) {
  const { value, error } = useRead(key(code), () => read<Dryer>(path(code)));
  return { value, failed: Boolean(error), retry: () => void refresh(key(code)) };
}

type Change = { config: Detection | null } | { session: Session; correction: Correction | null };

async function write(code: string, change: Change) {
  const base = path(code);
  if ("config" in change) return change.config ? submit("PUT", base, change.config) : submit("DELETE", base);
  const { session, correction } = change;
  const url = `${base}/${encodeURIComponent(session.id)}`;
  const revision = session.revision;
  return correction
    ? submit("PUT", url, { revision, ...correction })
    : submit("DELETE", `${url}?${new URLSearchParams({ revision })}`);
}

/** Never retry a conflict with a fresh revision; the person has to see the new record first. */
export function useDryerChange(code: string, close: () => void) {
  const mutation = useMutation(
    {
      mutationFn: async (change: Change) => {
        const response = await write(code, change);
        if (response?.ok) {
          const stale = "config" in change ? [key(code)] : affected("places", [code]);
          await Promise.all(stale.map(refresh));
          return null;
        }
        if (response?.status === 409) {
          await refresh(key(code));
          return {
            conflict: true,
            error: "The session is running or changed. Close and reopen to check the latest details.",
          };
        }
        const answer = await response?.json().catch(() => null);
        return { conflict: false, error: (answer?.error as string) || "The change could not be saved. Try again." };
      },
      onSuccess: (result) => {
        if (!result) close();
      },
    },
    queryClient,
  );
  return {
    save: mutation.mutate,
    busy: mutation.isPending,
    blocked: mutation.isPending || mutation.data?.conflict,
    error: mutation.data?.error,
    close: () => {
      if (!mutation.isPending) close();
    },
  };
}
