import type { InvoiceColor, InvoiceLine, InvoiceMatch, InvoiceReview } from "../data/invoice";
import { shared } from "./money";

/** Fields left out keep what the file said. */
export type Edit = {
  color?: InvoiceColor | null;
  pack?: number | null;
  quantity?: number;
  filament?: boolean;
  colors?: Record<number, InvoiceColor | null>;
};

export type Edits = Record<number, Edit>;

export const isBundle = (line: InvoiceLine) => line.match.kind === "bundle";
export const isFilament = (line: InvoiceLine) => line.match.kind !== "not_filament";
export const candidatesOf = (line: InvoiceLine) => ("candidates" in line.match ? line.match.candidates : []);
export const colorName = (color: InvoiceColor) => [color.filament, color.color].filter(Boolean).join(" · ");
export const colorOnly = (color: InvoiceColor) => color.color ?? color.filament;
export const TO_BE_CHOSEN = "To be chosen";

function kindOf(original: InvoiceLine, filament: boolean | undefined): InvoiceMatch {
  if (filament === undefined || (filament && isFilament(original))) return original.match;
  return filament ? { kind: "unmatched", candidates: [] } : { kind: "not_filament" };
}

function matchOf(original: InvoiceLine, edit: Edit): InvoiceMatch {
  const kind = kindOf(original, edit.filament);
  // A line left out stays out, whatever color was chosen for it before.
  if (kind.kind === "not_filament" || edit.color === undefined) return kind;
  return edit.color
    ? { kind: "matched", color: edit.color }
    : { kind: "unmatched", candidates: candidatesOf(original) };
}

function edited(line: InvoiceLine, edit: Edit = {}): InvoiceLine {
  const pack = edit.pack === undefined ? line.pack : edit.pack;
  const quantity = edit.quantity ?? line.quantity;
  const spools = pack === null ? null : pack * quantity;
  const price_each = line.gift ? 0 : spools ? shared(line.total, spools) : null;
  const match: InvoiceMatch = matchOf(line, edit);
  return { ...line, pack, quantity, spools, price_each, match };
}

export const editedLines = (review: InvoiceReview, edits: Edits) =>
  review.lines.map((line, at) => edited(line, edits[at]));

export const spoolsOf = (lines: readonly InvoiceLine[]) =>
  lines.filter(isFilament).reduce((sum, line) => sum + (line.spools ?? 0), 0);

export const totalOf = (lines: readonly InvoiceLine[]) =>
  lines.filter(isFilament).reduce((sum, line) => sum + line.total, 0);

export const colorAt = (edit: Edit | undefined, spot: number) => edit?.colors?.[spot] ?? null;

/** Reducing a bundle's count drops colors from the end, even if the count later grows again. */
export function withCount(edit: Edit = {}, pack: number | null, quantity: number): Edit {
  const spools = (pack ?? 0) * quantity;
  const colors = Object.entries(edit.colors ?? {}).filter(([spot]) => Number(spot) < spools);
  return { ...edit, pack, colors: Object.fromEntries(colors) };
}
