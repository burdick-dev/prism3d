import { day } from "../people/people";

/** An address or range allowed to reach the Spoolman-compatible API, and what is there (ADR 0014). */
export type Address = {
  id: string;
  /** One address bare, such as 192.168.1.42, or a range with its prefix, such as 192.168.1.40/29. */
  network: string;
  name: string;
  created_at: string;
  last_request_at: string | null;
};

export const unread = "The Spoolman-compatible API's addresses could not be read. Reload to try again.";
export const unchanged = "Nothing was changed. Try again.";
export const unconfirmed =
  "The connection dropped, so the change could not be confirmed. The list shows what was saved.";
export const empty =
  "No addresses yet, so nothing can reach the Spoolman-compatible API. Add the address of each printer that runs Moonraker or OctoPrint, and of Home Assistant.";
export const hint =
  "One address, such as 192.168.1.42, or a range, such as 192.168.1.40/29. List each printer and Home Assistant, not your whole network: anything at a listed address can change your spools.";
export const noAddress = "Give the address.";
export const noName = "Say what is at this address.";

/** When an entry was added, and when a request last came from it. */
export function addressLine(address: Address): string {
  const used = address.last_request_at ? `last request ${day(address.last_request_at)}` : "no request yet";
  return `Added ${day(address.created_at)} · ${used}`;
}

/** The Spoolman server to give each program, on the address this page was opened at. */
export function serverAddress(origin: string): string {
  return `${origin}/spoolman`;
}
