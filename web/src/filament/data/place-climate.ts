import { useEffect, useState } from "react";
import { useFilamentCapabilities } from "../host";
import { request } from "./request";

const roles = ["humidity", "temperature"] as const;
type Role = (typeof roles)[number];
type Source = { source: string; source_id: string };
type Binding = Source & { place: string; entities: Partial<Record<Role, string | null>> };
type Reading = { kind: Role; state: string; unit: string | null };
type Snapshot = Source & { readings: Record<string, Reading> };
export type Climate = Partial<Record<Role, string>>;
const READ_INTERVAL = 30_000;
const BATCH_SIZE = 200;

async function getBindings(place: string | undefined, signal: AbortSignal): Promise<Binding[]> {
  const response = await request("/api/filament/place-climate", { signal });
  if (!response.ok) return [];
  const { bindings } = (await response.json()) as { bindings: Binding[] };
  return place ? bindings.filter((binding) => binding.place === place) : bindings;
}

async function readBatch(entities: string[], signal: AbortSignal): Promise<Snapshot | null> {
  try {
    const response = await request("/api/home-assistant/climate/readings", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ entities }),
      signal,
    });
    return response.ok ? ((await response.json()) as Snapshot) : null;
  } catch {
    return null;
  }
}

function format(reading: Reading | undefined, role: Role): string {
  if (reading?.kind !== role || !reading.state.trim() || !Number.isFinite(Number(reading.state))) {
    return "Unavailable";
  }
  if (role === "humidity" && reading.unit === "%") return `${reading.state}% RH`;
  return reading.unit ? `${reading.state} ${reading.unit}` : reading.state;
}

function view(binding: Binding, snapshots: (Snapshot | null)[]): Climate {
  const climate: Climate = {};
  for (const role of roles) {
    const id = binding.entities[role];
    if (!id) continue;
    const snapshot = snapshots.find(
      (s) => s?.source_id && s.source_id === binding.source_id && s.source === binding.source && s.readings[id],
    );
    const reading = snapshot?.readings[id];
    climate[role] = format(reading, role);
  }
  return climate;
}

async function readClimate(bindings: Binding[], signal: AbortSignal) {
  const ids = [...new Set(bindings.flatMap(({ entities }) => roles.flatMap((role) => entities[role] ?? [])))];
  const snapshots: (Snapshot | null)[] = [];
  for (let i = 0; i < ids.length && !signal.aborted; i += BATCH_SIZE) {
    snapshots.push(await readBatch(ids.slice(i, i + BATCH_SIZE), signal));
  }
  return new Map(bindings.map((binding) => [binding.place, view(binding, snapshots)]));
}

/** Keep the place mapping in the filament service and the HA credential in the printer service. */
/** Each place's climate by its code, or only the place with code `place`. */
export function usePlaceClimate(place?: string) {
  const { climate } = useFilamentCapabilities();
  const [values, setValues] = useState<ReadonlyMap<string, Climate>>(() => new Map());
  useEffect(() => {
    if (!climate) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function refresh() {
      const bindings = await getBindings(place, controller.signal).catch(() => []);
      if (controller.signal.aborted) return;
      const next = await readClimate(bindings, controller.signal);
      if (controller.signal.aborted) return;
      setValues(next);
      // Retry failed lookups and discover bindings saved while the page is open.
      timer = setTimeout(() => void refresh(), READ_INTERVAL);
    }
    void refresh();
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [place, climate]);
  return values;
}
