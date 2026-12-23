import { isPrinterPlace, type PlaceKind } from "../../../../shared/web/src/filament-place";
import type { Printer } from "../../workshop/data/printers";
import { type Result, requestEmpty, requestJson } from "./api";
import type { DiscoverySource, Role, SensorType } from "./sensors";

const paths = {
  power: "/api/settings/home-assistant/power",
  climate: "/api/filament/place-climate",
};

export type Destination = { id: string; name: string; kind?: PlaceKind };
export type EntityChoices = Partial<Record<Role, string>>;
type LinkedEntities = Partial<Record<Role, string | null>>;

export type Binding = {
  target: string;
  revision: string;
  deviceId: string;
  deviceName: string;
  entities: EntityChoices;
  source?: DiscoverySource | undefined;
};
type CommonBinding = { revision: string; device_id: string; device_name: string; entities: LinkedEntities };
type PowerBinding = CommonBinding & { printer_id: string };
type ClimateBinding = CommonBinding & DiscoverySource & { place: string };

export type Link = DiscoverySource & {
  target: string;
  deviceId: string;
  deviceName: string;
  entities: EntityChoices;
  revision?: string | undefined;
};

function toBinding(dto: PowerBinding | ClimateBinding): Binding {
  return {
    target: "printer_id" in dto ? dto.printer_id : dto.place,
    revision: dto.revision,
    deviceId: dto.device_id,
    deviceName: dto.device_name,
    entities: Object.fromEntries(Object.entries(dto.entities).filter(([, id]) => id)),
    source: "place" in dto ? { source: dto.source, source_id: dto.source_id } : undefined,
  };
}

function mapped<T, U>(result: Result<T>, map: (data: T) => U): Result<U> {
  return result.ok ? { ok: true, data: map(result.data) } : result;
}

export function readPowerBindings(signal: AbortSignal) {
  return readBindings("power", signal);
}

export async function readClimateBindings(signal: AbortSignal) {
  const result = await readBindings("climate", signal);
  if (result.ok || signal.aborted || (result.status ?? 0) < 500) return result;

  // The filament service can be briefly unavailable when Settings first opens.
  // An empty binding list is a successful answer; only retry a failed service request.
  await new Promise<void>((done) => setTimeout(done, 250));
  return signal.aborted ? result : readBindings("climate", signal);
}

async function readBindings(type: SensorType, signal: AbortSignal) {
  const error = `Could not read saved ${type} sensors.`;
  const result = await requestJson<{ bindings: (PowerBinding | ClimateBinding)[] }>(paths[type], error, { signal });
  return mapped(result, ({ bindings }) => bindings.map(toBinding));
}

export function readPrinters(signal: AbortSignal): Promise<Result<Destination[]>> {
  return requestJson<Printer[]>("/api/printers", "Could not read printers.", { signal });
}

export async function readPlaces(signal: AbortSignal, printers: boolean): Promise<Result<Destination[]>> {
  type Places = { places: { code: string; name: string; kind: PlaceKind }[] };
  const result = await requestJson<Places>("/api/filament/places", "Could not read filament places.", { signal });
  // A place is a sensor's target by its code.
  return mapped(result, ({ places }) =>
    places
      .filter(
        ({ kind }) => kind === "shelf" || kind === "cabinet" || kind === "dryer" || (printers && isPrinterPlace(kind)),
      )
      .map(({ code, name, kind }) => ({ id: code, name, kind })),
  );
}

function bindingPath(type: SensorType, id: string) {
  return `${paths[type]}/${encodeURIComponent(id)}`;
}

export async function saveBinding(type: SensorType, link: Link) {
  const assignment = { device_id: link.deviceId, source: link.source, entities: link.entities };
  const body =
    type === "power" ? assignment : { ...assignment, device_name: link.deviceName, source_id: link.source_id };
  const path = bindingPath(type, link.target);
  const { revision } = link;
  const target = revision === undefined ? path : `${path}?${new URLSearchParams({ revision })}`;
  const result = await requestJson<PowerBinding | ClimateBinding>(
    target,
    revision === undefined ? "Could not add the sensor." : "Could not update the sensor.",
    { method: "PUT", body },
  );
  return mapped(result, toBinding);
}

export function removeBinding(type: SensorType, { target, revision }: Binding) {
  const path = `${bindingPath(type, target)}?${new URLSearchParams({ revision })}`;
  return requestEmpty(path, "Could not remove the sensor.", { method: "DELETE" });
}
