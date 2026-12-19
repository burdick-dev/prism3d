// What the person changes while reviewing an invoice (#361, Figma 729:242–729:249 and the bundle
// review): a line's match, counts and kind, and each bundle spool's color. Nothing is stored; the
// review shows the file's lines with these applied.
import type { InvoiceColor, InvoiceLine, InvoiceMatch, InvoiceReview } from "../data/invoice";
import { shared } from "./money";

/** One line's changes. A field left out keeps what the file says. */
export type Edit = {
  /** The catalog color chosen for the line, or null for to be chosen. */
  color?: InvoiceColor | null;
  /** Spools in one of what the line counts; null clears a bundle's entered count. */
  pack?: number | null;
  quantity?: number;
  /** Whether the line is filament, when the person says otherwise than the reader. */
  filament?: boolean;
  /** A bundle's spools' colors by their place; null is to be chosen. */
  colors?: Record<number, InvoiceColor | null>;
};

/** Changes by the line's place in the review. */
export type Edits = Record<number, Edit>;

/** A screen the review opens for one line, or for one spool of a bundle. */
export type Screen =
  | { kind: "match"; at: number }
  | { kind: "counts"; at: number }
  | { kind: "line-kind"; at: number }
  | { kind: "bundle-count"; at: number }
  | { kind: "color"; at: number; spot: number };

export const isBundle = (line: InvoiceLine) => line.match.kind === "bundle";
export const isFilament = (line: InvoiceLine) => line.match.kind !== "not_filament";

/** The candidates the file offers for the line; none for a line it matched or left out. */
const candidatesOf = (match: InvoiceMatch) => ("candidates" in match ? match.candidates : []);

function kindOf(line: InvoiceLine, filament: boolean | undefined): InvoiceLine {
  if (filament === undefined) return line;
  return filament
    ? { ...line, match: { kind: "unmatched", candidates: [] } }
    : { ...line, match: { kind: "not_filament" } };
}

function matchOf(line: InvoiceLine, original: InvoiceLine, color: InvoiceColor | null | undefined): InvoiceLine {
  if (color === undefined) return line;
  const match: InvoiceMatch = color
    ? { kind: "matched", color }
    : { kind: "unmatched", candidates: candidatesOf(original.match) };
  return { ...line, match };
}

function eachOf(line: InvoiceLine, spools: number | null): number | null {
  if (line.gift) return 0;
  return spools ? shared(line.total, spools) : null;
}

const packOf = (line: InvoiceLine, edit: Edit) => (edit.pack === undefined ? line.pack : edit.pack);

function countsOf(line: InvoiceLine, edit: Edit): InvoiceLine {
  const pack = packOf(line, edit);
  const quantity = edit.quantity ?? line.quantity;
  const spools = pack === null ? null : pack * quantity;
  return { ...line, pack, quantity, spools, price_each: eachOf(line, spools) };
}

/** The line as the review shows it with `edit` applied. */
export function edited(line: InvoiceLine, edit: Edit = {}): InvoiceLine {
  // The file gives a line that is not filament a pack of 1, so turned on it is one spool each.
  const kinded = kindOf(line, edit.filament);
  // A line left out stays out, whatever color was chosen for it before.
  return countsOf(isFilament(kinded) ? matchOf(kinded, line, edit.color) : kinded, edit);
}

/** The review's lines with the changes applied. */
export const editedLines = (review: InvoiceReview, edits: Edits) =>
  review.lines.map((line, at) => edited(line, edits[at]));

/** The spools the lines would add; a bundle without a count adds none until it has one. */
export const spoolsOf = (lines: InvoiceLine[]) =>
  lines.filter(isFilament).reduce((sum, line) => sum + (line.spools ?? 0), 0);

/** The lines' net merchandise; lines that are not filament are left out. */
export const totalOf = (lines: InvoiceLine[]) => lines.filter(isFilament).reduce((sum, line) => sum + line.total, 0);

/** A bundle spool's chosen color; null is to be chosen. */
export const colorAt = (edit: Edit | undefined, spot: number) => edit?.colors?.[spot] ?? null;

/** `edit` with the bundle's count saved, dropping the colors of spools past the new count. */
export function withCount(edit: Edit = {}, pack: number | null, quantity: number): Edit {
  const spools = (pack ?? 0) * quantity;
  const colors = Object.entries(edit.colors ?? {}).filter(([spot]) => Number(spot) < spools);
  return { ...edit, pack, colors: Object.fromEntries(colors) };
}
