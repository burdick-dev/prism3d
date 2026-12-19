// A bundle's spools (ADR 0026, #361): the count its name gives, or the one the person enters, and the
// total shared evenly among them, free spools included.
import type { InvoiceLine, InvoiceReview } from "../data/invoice";

/** The most spools one bundle can hold, as the count field allows. */
export const MAX_BUNDLE = 99;

/** Spools per bundle the person entered, by the line's place; a line not here keeps its `pack`. */
export type Counts = Record<number, number>;

export const isBundle = (line: InvoiceLine) => line.match.kind === "bundle";

/** Spools in each bundle of the line, or null while nobody has said. */
export const countOf = (counts: Counts, at: number, line: InvoiceLine): number | null => counts[at] ?? line.pack;

/** `value`'s size as a whole number of `scale`ths, exactly as the service wrote it. */
function decimal(value: number): { units: bigint; scale: bigint } {
  const text = Math.abs(value).toString();
  const plain = text.includes("e") ? Math.abs(value).toFixed(12) : text;
  const [whole, fraction = ""] = plain.split(".");
  return { units: BigInt(whole + fraction), scale: 10n ** BigInt(fraction.length) };
}

/**
 * The line's total shared evenly among `spools`, to the cent, half a cent rounding away from zero,
 * as the service does. It is worked in whole numbers, since floats keep 4.27 / 2 just under 2.135.
 */
export function shared(total: number, spools: number): number {
  const { units, scale } = decimal(total);
  const divisor = scale * BigInt(spools);
  const cents = (2n * units * 100n + divisor) / (2n * divisor);
  return (Math.sign(total) * Number(cents)) / 100;
}

/** What a bundle's own count changes in the service's `spools`, which leaves out a bundle without one. */
function change(counts: Counts, at: number, line: InvoiceLine): number {
  const count = countOf(counts, at, line);
  return count === null ? 0 : line.quantity * count - (line.spools ?? 0);
}

/** Spools the review would add, with the counts entered for bundles. */
export function spoolsToAdd(review: InvoiceReview, counts: Counts): number {
  const bundles = review.lines.map((line, at) => (isBundle(line) ? change(counts, at, line) : 0));
  return bundles.reduce((sum, value) => sum + value, review.spools);
}

/** The places of the bundles not yet counted, which the summary names. */
export const uncounted = (review: InvoiceReview, counts: Counts) =>
  review.lines.flatMap((line, at) => (isBundle(line) && countOf(counts, at, line) === null ? [at] : []));
