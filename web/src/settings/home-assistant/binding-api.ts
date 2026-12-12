import type { Places } from "../../filament/data/places";
import type { Printer } from "../../workshop/data/printers";
import { type Result, requestEmpty, requestJson } from "./api";
import type { DiscoverySource, Role, SensorType } from "./sensors";

const paths = {
  power: "/api/settings/home-assistant/power",
  climate: "/api/filament/place-climate",
};

export type Destination = { id: string; name: string };
export type EntityChoices = Partial<Record<Role, string>>;
type LinkedEntities = Partial<Record<Role, string | null>>;

export type Binding = {
  target: string;
  revision: string;
  deviceName: string;
  entities: LinkedEntities;
};
type CommonBinding = { revision: string; device_id: string; device_name: string; entities: LinkedEntities };
type PowerBinding = CommonBinding & { printer_id: string };
type ClimateBinding = CommonBinding & DiscoverySource & { place_id: string };

export type Link = DiscoverySource & { target: string; deviceId: string; deviceName: string; entities: EntityChoices };

function toBinding(dto: PowerBinding | ClimateBinding): Binding {
  return {
    target: "printer_id" in dto ? dto.printer_id : dto.place_id,
    revision: dto.revision,
    deviceName: dto.device_name,
    entities: dto.entities,
  };
}

function mapped<T, U>(result: Result<T>, map: (data: T) => U): Result<U> {
  return result.ok ? { ok: true, data: map(result.data) } : result;
}

export function readPowerBindings(signal: AbortSignal) {
  return readBindings("power", signal);
}

export function readClimateBindings(signal: AbortSignal) {
  return readBindings("climate", signal);
}

async function readBindings(type: SensorType, signal: AbortSignal) {
  const error = `Could not read saved ${type} sensors.`;
  const result = await requestJson<{ bindings: (PowerBinding | ClimateBinding)[] }>(paths[type], error, { signal });
  return mapped(result, ({ bindings }) => bindings.map(toBinding));
}

export function readPrinters(signal: AbortSignal): Promise<Result<Destination[]>> {
  return requestJson<Printer[]>("/api/printers", "Could not read printers.", { signal });
}

export async function readPlaces(signal: AbortSignal): Promise<Result<Destination[]>> {
  const result = await requestJson<Places>("/api/filament/places", "Could not read filament places.", { signal });
  return mapped(result, ({ places }) =>
    places.filter(({ kind }) => kind === "shelf" || kind === "cabinet" || kind === "ams" || kind === "external"),
  );
}

function bindingPath(type: SensorType, id: string) {
  return `${paths[type]}/${encodeURIComponent(id)}`;
}

export async function addBinding(type: SensorType, link: Link) {
  const assignment = { device_id: link.deviceId, source: link.source, entities: link.entities };
  const body =
    type === "power" ? assignment : { ...assignment, device_name: link.deviceName, source_id: link.source_id };
  const result = await requestJson<PowerBinding | ClimateBinding>(
    bindingPath(type, link.target),
    "Could not add the sensor.",
    { method: "PUT", body },
  );
  return mapped(result, toBinding);
}

export function removeBinding(type: SensorType, { target, revision }: Binding) {
  const path = `${bindingPath(type, target)}?${new URLSearchParams({ revision })}`;
  return requestEmpty(path, "Could not remove the sensor.", { method: "DELETE" });
}
