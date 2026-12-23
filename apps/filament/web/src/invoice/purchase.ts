import type { InvoiceColor, InvoiceLine, InvoiceReview } from "../data/invoice";
import type { Destination } from "../data/on-order";
import { candidatesOf, colorAt, colorName, type Edits, isBundle, isFilament, TO_BE_CHOSEN } from "./edits";

export type PurchaseSpool = { color_id: string } | { candidates: string[] };

type PurchaseLine = {
  name: string;
  total: number;
  gift: boolean;
  bought_as: InvoiceLine["bought_as"];
  net_grams: number | null;
  spools: PurchaseSpool[];
};

export type Arrival = { on_order: true } | { to: Destination };
export type Purchase = { order: InvoiceReview["order"]; lines: PurchaseLine[] } & Arrival;
export type Imported = { spools: { id: string; code: string }[] };

type Kept = { spool: PurchaseSpool; name: string };

function keep(color: InvoiceColor | null, candidates: string[]): Kept {
  if (!color) return { spool: { candidates }, name: TO_BE_CHOSEN };
  return { spool: { color_id: color.id }, name: colorName(color) };
}

function keptOf(line: InvoiceLine, edit: Edits[number] | undefined): Kept[] {
  if (!isFilament(line)) return [];
  const candidates = candidatesOf(line).map((color) => color.id);
  const matched = line.match.kind === "matched" ? line.match.color : null;
  return Array.from({ length: line.spools ?? 0 }, (_, spot) =>
    keep(isBundle(line) ? colorAt(edit, spot) : matched, candidates),
  );
}

/** Order matters: the service answers spool codes in the order the purchase sent them. */
export function purchaseContents(lines: readonly InvoiceLine[], edits: Edits) {
  const names: string[] = [];
  const purchaseLines = lines.flatMap((line, at): PurchaseLine[] => {
    const kept = keptOf(line, edits[at]);
    if (!kept.length) return [];
    names.push(...kept.map(({ name }) => name));
    return [
      {
        name: [line.name, line.color].filter(Boolean).join(" · "),
        total: line.total,
        gift: line.gift,
        bought_as: line.bought_as,
        net_grams: line.net_grams,
        spools: kept.map(({ spool }) => spool),
      },
    ];
  });
  return { lines: purchaseLines, names };
}

/** Names in first-seen order, with their counts, for Check and import. */
export function countedNames(names: readonly string[]): string[] {
  const counts = new Map<string, number>();
  for (const name of names) counts.set(name, (counts.get(name) ?? 0) + 1);
  return [...counts].map(([name, count]) => `${count} × ${name}`);
}

function importedSpool(value: unknown): value is Imported["spools"][number] {
  return (
    typeof value === "object" &&
    value !== null &&
    "id" in value &&
    typeof value.id === "string" &&
    "code" in value &&
    typeof value.code === "string"
  );
}

export function confirmedImport(value: unknown, expected: number): value is Imported {
  return (
    typeof value === "object" &&
    value !== null &&
    "spools" in value &&
    Array.isArray(value.spools) &&
    value.spools.length === expected &&
    value.spools.every(importedSpool)
  );
}
