import type { Mutation, Resource } from "@prism3d/shared/runtime";
import {
  answer,
  day,
  filament,
  httpRefusal,
  list,
  nullableText,
  record,
  refusal,
  send,
  text,
  unchanged,
} from "./transport";

export type Address = {
  id: string;
  network: string;
  name: string;
  created_at: string;
  last_request_at: string | null;
  tailnet_device?: string | null;
  device_gone_since?: string | null;
};
export type AddressRow = Address & { ids: string[] };

export type Device = {
  id: string;
  name: string;
  os: string;
  addresses: string[];
  online: boolean;
  last_seen: string | null;
  listed_as: string | null;
};

export const unread = "The Spoolman-compatible API's addresses could not be read. Reload to try again.";
export const empty =
  "No addresses yet, so nothing can reach the Spoolman-compatible API. Add the address of each printer that runs Moonraker or OctoPrint, and of Home Assistant.";
export const hint =
  "One address, such as 192.168.1.42, or a range, such as 192.168.1.40/29. List each printer and Home Assistant, not your whole network: anything at a listed address can change your spools.";
export const noDevices = "No devices on the tailnet yet, or none with an address.";
export const pickIntro =
  "Choose a device. Its entry follows the device's tailnet addresses, read again every five minutes and whenever Settings opens.";
export const tailnetChanged = "prism3d:tailscale";

/** Group the entries by device, in first-address order, with each device's latest activity. */
export function addressRows(addresses: Address[]): AddressRow[] {
  const rows: AddressRow[] = [];
  const devices = new Map<string, AddressRow>();
  for (const address of addresses) {
    const device = address.tailnet_device;
    const row = device ? devices.get(device) : undefined;
    if (row) {
      row.ids.push(address.id);
      row.network += `, ${address.network}`;
      const used = address.last_request_at;
      if (used && (!row.last_request_at || Date.parse(used) > Date.parse(row.last_request_at)))
        row.last_request_at = used;
    } else {
      const added = { ...address, ids: [address.id] };
      if (device) devices.set(device, added);
      rows.push(added);
    }
  }
  return rows;
}

export function addressLine(row: AddressRow): string {
  const used = row.last_request_at ? `last request ${day(row.last_request_at)}` : "no request yet";
  if (row.device_gone_since) {
    const kept = row.ids.length > 1 ? "its last addresses" : "its last address";
    return `Gone from the tailnet since ${day(row.device_gone_since)} · kept at ${kept} until you remove it`;
  }
  if (row.tailnet_device) return `Follows the tailnet device ${row.name} · ${used}`;
  return `Added ${day(row.created_at)} · ${used}`;
}

export function deviceLine(device: Device): string {
  const { os, listed_as: listed, online, last_seen: seen } = device;
  const system = !os ? "Unknown system" : os === os.toLowerCase() ? os.charAt(0).toUpperCase() + os.slice(1) : os;
  if (listed) return `${system} · already listed as ${listed} · tailnet device`;
  if (online) return `${system} · online now`;
  return seen ? `${system} · last seen ${day(seen)}` : system;
}

const path = "spoolman/addresses";

function isAddress(value: unknown): value is Address {
  if (!record(value)) return false;
  const { id, network, name, created_at, last_request_at, tailnet_device, device_gone_since } = value;
  return (
    text(id) &&
    text(network) &&
    text(name) &&
    text(created_at) &&
    nullableText(last_request_at) &&
    (tailnet_device === undefined || nullableText(tailnet_device)) &&
    (device_gone_since === undefined || nullableText(device_gone_since))
  );
}

function isDevice(value: unknown): value is Device {
  if (!record(value)) return false;
  const { id, name, os, addresses, online, last_seen, listed_as } = value;
  return (
    text(id) &&
    text(name) &&
    text(os) &&
    Array.isArray(addresses) &&
    addresses.every(text) &&
    typeof online === "boolean" &&
    nullableText(last_seen) &&
    nullableText(listed_as)
  );
}

export const addresses: Resource<Address[]> = {
  owner: filament,
  key: ["spoolman", "addresses"],
  async read(context) {
    return list((await answer(await send(context, path), unread))["addresses"], isAddress);
  },
};

export const devices: Resource<Device[] | null> = {
  owner: filament,
  key: ["tailscale", "devices"],
  async read(context) {
    const response = await send(context, "tailscale/devices");
    if (response.status === 404) return null;
    return list((await answer(response, "The tailnet devices could not be read."))["devices"], isDevice);
  },
};

type NewEntry = { network: string; name: string } | { device: string };

export const addEntry: Mutation<NewEntry, "added" | "lost"> = {
  owner: filament,
  record: (input) => ("device" in input ? [...addresses.key, "tailnet", input.device] : addresses.key),
  async write(input, context) {
    const response = await send(context, "device" in input ? `${path}/tailnet` : path, "POST", input).catch(() => null);
    if (!response) return "lost";
    if (response.status === 201) return "added";
    if ([404, 409, 422].includes(response.status)) throw await refusal(response, unchanged);
    throw httpRefusal(response, unchanged);
  },
  effects(_, _input, cache) {
    cache.invalidate(addresses.key, devices.key);
  },
};

export const removeEntry: Mutation<AddressRow, "gone" | "lost" | Error> = {
  owner: filament,
  record: (row) =>
    row.tailnet_device ? [...addresses.key, "tailnet", row.tailnet_device] : [...addresses.key, row.id],
  async write({ ids }, context) {
    const outcomes = await Promise.all(
      ids.map(async (id) => {
        const response = await send(context, `${path}/${encodeURIComponent(id)}`, "DELETE").catch(() => null);
        if (!response) return null;
        if (response.status === 204 || response.status === 404) return true;
        return httpRefusal(response, unchanged);
      }),
    );
    const refused = outcomes.find((outcome) => outcome instanceof Error);
    if (!refused) return outcomes.every(Boolean) ? "gone" : "lost";
    // A failed group can still have removed some addresses.
    return refused;
  },
  effects(_, _input, cache) {
    cache.invalidate(addresses.key, devices.key);
  },
};
