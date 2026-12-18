import * as list from "../address-list/requests";
import { type Address, unread } from "./addresses";

/** What the section shows, and how a request changes it. */
export type Screen = list.Screen<Address[]>;

const addresses: list.List<Address[]> = {
  path: "/api/filament/spoolman/addresses",
  unread,
  read: (body) => (body as { addresses?: Address[] }).addresses ?? null,
};

/** Reads the addresses into the screen, or says why they could not be read. */
export const load = (screen: Screen) => list.load(addresses, screen);

/** Adds an entry: null once added, or the server's refusal for the form to show. */
export const add = (network: string, name: string, screen: Screen) => list.add(addresses, network, name, screen);

/** Removes an entry. True once it is gone, including when someone else removed it first. */
export const remove = (id: string, screen: Screen) => list.remove(addresses, id, screen);

/** Removes every entry of a row, such as a tailnet device's addresses. True once all are gone. */
export const removeRow = (ids: string[], screen: Screen) => list.removeAll(addresses, ids, screen);

/**
 * Adds a tailnet device: an entry for each of its addresses, which follow it. Answers null once
 * added, or why it was not; a lost answer reloads the list, which shows whether it was.
 */
export async function addDevice(device: string, screen: Screen): Promise<string | null> {
  const sent = await list.send(addresses, `${addresses.path}/tailnet`, { device }, screen);
  return sent === "done" || sent === "lost" ? null : sent;
}
