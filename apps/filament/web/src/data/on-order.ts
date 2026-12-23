// Spools on order (#361, ADR 0026): bought but not yet arrived, and Receive, which puts them in a
// place and so into stock. Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import { read } from "./catalog";
import type { SpotChoice } from "./places";
import { type Changed, send } from "./spool-changes";
import type { FilamentName, SpoolColor } from "./spools";

export type OnOrderSpool = {
  id: string;
  code: string;
  color: SpoolColor | null;
  filament: FilamentName | null;
  /** What the seller called a spool whose filament is still to be chosen. */
  to_choose: string | null;
  starting_grams: number;
  price: number | null;
  currency: string | null;
  bought_on: string | null;
  seller: string | null;
  order_number: string | null;
};

export const getOnOrder = async (context: RequestContext) =>
  (await read<{ spools: OnOrderSpool[] }>("/api/filament/spools/on-order", context)).spools;

/** An arrival goes to Holding (null place) or a physical place with an optional spot. */
export type Destination = { place: null } | ({ place: string } & SpotChoice);

export const receiveSpools = (codes: string[], to: Destination): Promise<Changed<{ received: string[] }>> =>
  send("POST", "/api/filament/spools/receive", { spools: codes, to });

export const RECEIVE = "/filament/receive";

/** Receive's address for the spools with `codes`. */
export const receiveHref = (codes: string[]) => `${RECEIVE}?spools=${codes.join(",")}`;

/** The codes Receive's address names, in capitals, each once. */
export function receiving(search: string): string[] {
  const named = new URLSearchParams(search).get("spools") ?? "";
  const codes = named.split(",").map((code) => code.trim().toUpperCase());
  return [...new Set(codes.filter(Boolean))];
}

/** "PLA Basic · Jade White", or what the seller called a spool whose filament is to be chosen. */
export function orderedName(spool: OnOrderSpool): string {
  const parts = [spool.filament?.name, spool.color?.name].filter(Boolean);
  return parts.length ? parts.join(" · ") : (spool.to_choose ?? "Unknown filament");
}

/** "BL-10482 · Bambu Lab", or nothing known about the order. */
export function orderLine(spool: OnOrderSpool): string {
  return [spool.order_number, spool.seller].filter(Boolean).join(" · ");
}
