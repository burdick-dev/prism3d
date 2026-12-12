export const roleLabel = {
  plug_state: "Plug state",
  power: "Live power",
  energy: "Cumulative energy",
  humidity: "Humidity",
  temperature: "Temperature",
};

export type Role = keyof typeof roleLabel;

export type Entity = {
  id: string;
  name: string;
  kind: Role;
  state: string;
  unit: string | null;
};

export type Device = { id: string; name: string; area: string | null; entities: Entity[] };
export type DiscoverySource = { source: string; source_id: string };
export type Discovery = DiscoverySource & { devices: Device[] };

export const sensorTypes = {
  power: { label: "Power meter / smart plug", roles: ["plug_state", "power", "energy"] },
  climate: { label: "Climate sensor", roles: ["humidity", "temperature"] },
} satisfies Record<string, { label: string; roles: Role[] }>;

export type SensorType = keyof typeof sensorTypes;

export function rolesFor(device: Device, type: SensorType) {
  return sensorTypes[type].roles.map((kind) => ({
    kind,
    label: roleLabel[kind],
    entities: device.entities.filter((entity) => entity.kind === kind),
  }));
}

export function searchDevices(devices: Device[], type: SensorType, query: string) {
  const search = query.trim().toLowerCase();
  return devices.filter(
    (device) =>
      (device.name.toLowerCase().includes(search) || device.area?.toLowerCase().includes(search)) &&
      rolesFor(device, type).some((role) => role.entities.length > 0),
  );
}

export function reading({ kind, state, unit }: Entity) {
  if (!state || state === "unknown" || state === "unavailable") return "Unavailable";
  if (kind === "plug_state" && (state === "on" || state === "off")) return state === "on" ? "On" : "Off";
  return unit ? `${state} ${unit}` : state;
}
