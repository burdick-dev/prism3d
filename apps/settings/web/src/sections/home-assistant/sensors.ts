import { list, object, optionalText, text } from "./requests";

export const roleLabel = {
  plug_state: "Plug state",
  humidity: "Humidity",
  temperature: "Temperature",
  power: "Live power",
  energy: "Cumulative energy",
};

export type Role = keyof typeof roleLabel;
export type Choices = Partial<Record<Role, string>>;
export type Entity = { id: string; name: string; kind: Role; state: string; unit: string | null };
export type Device = { id: string; name: string; area: string | null; entities: Entity[] };
export type Source = { source: string; source_id: string };
export type Discovery = Source & { devices: Device[] };

export const sensorTypes = {
  power: { label: "Power meter / smart plug", destination: "printer", roles: ["plug_state", "power", "energy"] },
  climate: { label: "Place sensor", destination: "place", roles: ["humidity", "temperature", "power", "energy"] },
} satisfies Record<string, { label: string; destination: "printer" | "place"; roles: readonly Role[] }>;

export type SensorType = keyof typeof sensorTypes;

function isRole(key: unknown): key is Role {
  return typeof key === "string" && Object.hasOwn(roleLabel, key);
}

function entity(value: unknown): Entity {
  const { id, name, kind, state, unit } = object(value);
  if (!isRole(kind)) throw new TypeError("Unknown Home Assistant entity role");
  return { id: text(id), name: text(name), kind, state: text(state), unit: optionalText(unit) };
}

export function discoveryFrom(value: unknown): Discovery {
  const { source, source_id, devices } = object(value);
  return {
    source: text(source),
    source_id: text(source_id),
    devices: list(devices, (device) => {
      const { id, name, area, entities } = object(device);
      return { id: text(id), name: text(name), area: optionalText(area), entities: list(entities, entity) };
    }),
  };
}

export function rolesFor(device: Device, type: SensorType) {
  return sensorTypes[type].roles.map((kind) => ({
    kind,
    label: roleLabel[kind],
    entities: device.entities.filter((item) => item.kind === kind),
  }));
}

export function searchDevices(devices: readonly Device[], type: SensorType, query: string) {
  const search = query.trim().toLowerCase();
  return devices.filter(
    (device) =>
      (device.name.toLowerCase().includes(search) || device.area?.toLowerCase().includes(search)) &&
      rolesFor(device, type).some((role) => role.entities.length > 0),
  );
}

export function reading({ kind, state, unit }: Entity) {
  if (!state || state === "unknown" || state === "unavailable") return "Unavailable";
  if (kind === "plug_state") return switchReading(state);
  return unit ? `${state} ${unit}` : state;
}

function switchReading(state: string) {
  if (state === "on") return "On";
  return state === "off" ? "Off" : state;
}
