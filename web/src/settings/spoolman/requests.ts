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
