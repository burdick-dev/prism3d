// Importing a reviewed purchase (#361, ADR 0026): the lines as the person left them, each with its
// spools, sent to the filament service, which adds them all or none. Nothing here renders.

import type { InvoiceColor, InvoiceLine, InvoiceReview } from "../data/invoice";
import type { SpotChoice } from "../data/places";
import { keys, refresh } from "../data/query";
import { type Changed, send } from "../data/spool-changes";
import { colorAt, type Edits, isBundle, isFilament } from "./edits";

/** One spool: a catalog color, or a filament to be chosen from its likely colors. */
export type PurchaseSpool = { color_id: string } | { candidates: string[] };

export type PurchaseLine = {
  name: string;
  total: number;
  gift: boolean;
  bought_as: InvoiceLine["bought_as"];
  net_grams: number | null;
  spools: PurchaseSpool[];
};

/** Where the spools go: a place, at a spot when it has spots; or nowhere yet, on order. */
export type Arrival = { on_order: true } | { to: { place: string } & SpotChoice };

export type Purchase = { order: InvoiceReview["order"]; lines: PurchaseLine[] } & Arrival;

export type Imported = { spools: { id: string; code: string }[] };

/** A spool kept, with its name as Check and import counts it. */
type Kept = { spool: PurchaseSpool; name: string };

/** The name a spool whose filament is not chosen yet is counted under. */
export const TO_BE_CHOSEN = "To be chosen";

/** "PLA Basic · Jade White", as a spool whose filament is to be chosen keeps it. */
export const lineName = (line: InvoiceLine) => [line.name, line.color].filter(Boolean).join(" · ");

const colorName = (color: InvoiceColor) => [color.filament, color.color].filter(Boolean).join(" · ");

const candidatesOf = (line: InvoiceLine) =>
  "candidates" in line.match ? line.match.candidates.map((color) => color.id) : [];

const matchedColor = (line: InvoiceLine) => (line.match.kind === "matched" ? line.match.color : null);

/** A spool of `color`, or to be chosen from `candidates` when it has none. */
function keep(color: InvoiceColor | null, candidates: string[]): Kept {
  if (!color) return { spool: { candidates }, name: TO_BE_CHOSEN };
  return { spool: { color_id: color.id }, name: colorName(color) };
}

/** The line's spools: each a bundle's chosen color, or the line's match. */
function keptOf(line: InvoiceLine, edits: Edits, at: number): Kept[] {
  const colorAtSpot = (spot: number) => (isBundle(line) ? colorAt(edits[at], spot) : matchedColor(line));
  const spots = Array.from({ length: line.spools ?? 0 }, (_, spot) => spot);
  return spots.map((spot) => keep(colorAtSpot(spot), candidatesOf(line)));
}

/** The filament lines with spools, as the person left them, each with its spools. */
function keptLines(lines: InvoiceLine[], edits: Edits) {
  return lines
    .map((line, at) => ({ line, kept: keptOf(line, edits, at) }))
    .filter(({ line, kept }) => isFilament(line) && kept.length > 0);
}

/** The lines the import sends. */
export function purchaseLines(lines: InvoiceLine[], edits: Edits): PurchaseLine[] {
  return keptLines(lines, edits).map(({ line, kept }) => ({
    name: lineName(line),
    total: line.total,
    gift: line.gift,
    bought_as: line.bought_as,
    net_grams: line.net_grams,
    spools: kept.map(({ spool }) => spool),
  }));
}

/** Every spool's name, in the order the service answers their codes. */
export const spoolNames = (lines: InvoiceLine[], edits: Edits) =>
  keptLines(lines, edits).flatMap(({ kept }) => kept.map(({ name }) => name));

/** "4 × PLA Basic · Jade White", "1 × To be chosen": how many spools of each name, first seen first. */
export function countedNames(names: string[]): string[] {
  const counts = new Map<string, number>();
  for (const name of names) counts.set(name, (counts.get(name) ?? 0) + 1);
  return [...counts].map(([name, count]) => `${count} × ${name}`);
}

/** Adds the purchase's spools, all or none, and marks the lists they join old. */
export async function importPurchase(purchase: Purchase): Promise<Changed<Imported>> {
  const saved = await send<Imported>("POST", "/api/filament/invoices/import", purchase);
  if (saved.ok) await Promise.all([refresh(keys.shelf), refresh(keys.onOrder)]);
  return saved;
}
