import type { RequestContext, Resource } from "@prism3d/shared/runtime";
import { roles } from "../../../../../shared/web/src/filament-place";
import { keys, resource } from "./query";
import { request } from "./request";

export { placeRoleLabels } from "../../../../../shared/web/src/filament-place";

type Role = (typeof roles)[number];
type Source = { source: string; source_id: string };
type Binding = Source & { place: string; device: string | undefined; entities: Partial<Record<Role, string>> };
type Reading = { kind: Role; state: string; unit: string | null };
type Snapshot = Source & { readings: ReadonlyMap<string, Reading> };
type Climate = { role: Role; value: string; device: string | undefined }[];
const READ_INTERVAL = 30_000;
const BATCH_SIZE = 200;

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function bindingsOf(value: unknown): Binding[] {
  if (!object(value) || !Array.isArray(value["bindings"])) return [];
  return value["bindings"].flatMap((item: unknown) => {
    if (!object(item)) return [];
    const { place, source, source_id, device_name, entities } = item;
    if (typeof place !== "string" || typeof source !== "string" || typeof source_id !== "string" || !object(entities)) {
      return [];
    }
    const bindings: Binding["entities"] = {};
    for (const role of roles) {
      const id = entities[role];
      if (typeof id === "string" && id) bindings[role] = id;
    }
    return [
      {
        place,
        source,
        source_id,
        device: typeof device_name === "string" ? device_name : undefined,
        entities: bindings,
      },
    ];
  });
}

function readingOf(value: unknown): Reading | null {
  if (!object(value)) return null;
  const { kind, state, unit } = value;
  const role = roles.find((role) => role === kind);
  if (!role || typeof state !== "string" || (unit !== null && typeof unit !== "string")) return null;
  return { kind: role, state, unit };
}

function snapshotOf(value: unknown): Snapshot | null {
  if (!object(value)) return null;
  const { source, source_id, readings } = value;
  if (typeof source !== "string" || typeof source_id !== "string" || !object(readings)) return null;
  const values = new Map<string, Reading>();
  for (const [id, item] of Object.entries(readings)) {
    const reading = readingOf(item);
    if (reading) values.set(id, reading);
  }
  return { source, source_id, readings: values };
}

async function readOrNull(context: RequestContext, path: string, init?: RequestInit): Promise<unknown> {
  try {
    const response = await request(path, init ?? {}, context);
    return response.ok ? await response.json() : null;
  } catch {
    context.signal.throwIfAborted();
    return null;
  }
}

function format(reading: Reading | undefined, role: Role): string {
  if (reading?.kind !== role || !reading.state.trim() || !Number.isFinite(Number(reading.state))) return "Unavailable";
  if (role === "humidity" && reading.unit === "%") return `${reading.state}% RH`;
  return reading.unit ? `${reading.state} ${reading.unit}` : reading.state;
}

function view(binding: Binding, snapshots: readonly Snapshot[]): Climate {
  return roles.flatMap((role) => {
    const id = binding.entities[role];
    if (!id) return [];
    const snapshot = snapshots.find(
      (item) => item.source_id === binding.source_id && item.source === binding.source && item.readings.has(id),
    );
    return [{ role, value: format(snapshot?.readings.get(id), role), device: binding.device }];
  });
}

async function readClimate(context: RequestContext, ids: readonly string[]): Promise<Snapshot[]> {
  const snapshots: Snapshot[] = [];
  for (let start = 0; start < ids.length; start += BATCH_SIZE) {
    const value = await readOrNull(context, "/api/home-assistant/climate/readings", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ entities: ids.slice(start, start + BATCH_SIZE) }),
    });
    const snapshot = snapshotOf(value);
    if (snapshot) snapshots.push(snapshot);
  }
  return snapshots;
}

export const climateBindings = resource([...keys.places, "climate bindings"], async (context) => {
  const response = await request("/api/filament/place-climate", {}, context);
  if (!response.ok) throw new Error("Place climate bindings unavailable");
  return bindingsOf(await response.json());
});

/** External samples refresh independently of inventory and built-in AMS readings. */
export function climateReadings(bindings: readonly Binding[]): Resource<readonly Snapshot[]> | undefined {
  const ids = [...new Set(bindings.flatMap(({ entities }) => Object.values(entities)))].sort();
  if (!ids.length) return undefined;
  return {
    owner: { id: "host" },
    key: ["filament", "place climate readings", ids],
    staleTime: READ_INTERVAL,
    pollWhileDisconnected: READ_INTERVAL,
    read: (context) => readClimate(context, ids),
  };
}

export function climateFor(code: string, bindings: readonly Binding[], readings: readonly Snapshot[]): Climate {
  return bindings.filter(({ place }) => place === code).flatMap((binding) => view(binding, readings));
}
