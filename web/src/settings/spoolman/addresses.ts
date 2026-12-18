import { day } from "../people/people";

export { noAddress, noName, unchanged, unconfirmed } from "../address-list/requests";

/** An address or range allowed to reach the Spoolman-compatible API, and what is there (ADR 0014). */
export type Address = {
  id: string;
  /** One address bare, such as 192.168.1.42, or a range with its prefix, such as 192.168.1.40/29. */
  network: string;
  name: string;
  created_at: string;
  last_request_at: string | null;
  /** The tailnet device the entry follows, when it was added from one (ADR 0025). */
  tailnet_device?: string | null;
  /** When that device left the tailnet: its entries stay at its last addresses. */
  device_gone_since?: string | null;
};

/** An entry as Settings lists it: one per address or range, but one for all of a tailnet device's addresses. */
export type AddressRow = Address & { ids: string[]; label?: string };

export const unread = "The Spoolman-compatible API's addresses could not be read. Reload to try again.";
export const empty =
  "No addresses yet, so nothing can reach the Spoolman-compatible API. Add the address of each printer that runs Moonraker or OctoPrint, and of Home Assistant.";
export const hint =
  "One address, such as 192.168.1.42, or a range, such as 192.168.1.40/29. List each printer and Home Assistant, not your whole network: anything at a listed address can change your spools.";

const latest = (a: string | null, b: string | null) => (!a || (b && Date.parse(b) > Date.parse(a)) ? b : a);

/** The entries as rows: a tailnet device's addresses together, in the order the first of each was added. */
export function addressRows(addresses: Address[]): AddressRow[] {
  const rows: AddressRow[] = [];
  const devices = new Map<string, AddressRow>();
  for (const address of addresses) {
    const device = address.tailnet_device;
    const row = device ? devices.get(device) : undefined;
    if (row) {
      row.ids.push(address.id);
      row.network = `${row.network}, ${address.network}`;
      row.last_request_at = latest(row.last_request_at, address.last_request_at);
      continue;
    }
    const added: AddressRow = { ...address, ids: [address.id] };
    if (device) {
      added.label = `${address.name} · tailnet device`;
      devices.set(device, added);
    }
    rows.push(added);
  }
  return rows;
}

/** When an entry was added, or which device it follows, and when a request last came from it. */
export function addressLine(row: AddressRow): string {
  const used = row.last_request_at ? `last request ${day(row.last_request_at)}` : "no request yet";
  if (row.device_gone_since) {
    const kept = row.ids.length > 1 ? "its last addresses" : "its last address";
    return `Gone from the tailnet since ${day(row.device_gone_since)} · kept at ${kept} until you remove it`;
  }
  if (row.tailnet_device) return `Follows the tailnet device ${row.name} · ${used}`;
  return `Added ${day(row.created_at)} · ${used}`;
}

/** The Spoolman server to give each program, on the address this page was opened at. */
export function serverAddress(origin: string): string {
  return `${origin}/spoolman`;
}
