import { counted, weight } from "../data/format";
import { type InvoiceColor, type InvoiceLine, money } from "../data/invoice";
import { Swatch } from "../swatch";

export const twoDigits = (at: number) => String(at + 1).padStart(2, "0");

/** One line of the review (Figma 729:235): what it is, what it adds, and what it costs. A bundle is a `BundleCard`. */
export function LineCard({ at, line, currency }: { at: number; line: InvoiceLine; currency: string | null }) {
  const { match } = line;
  const label = `${twoDigits(at)} / ${eyebrow(line)}`;
  return (
    <article className="invoice-line" data-kind={match.kind} aria-label={`Line ${twoDigits(at)}`}>
      <p className="invoice-eyebrow">{label}</p>
      <div className="invoice-line-body">
        {match.kind === "matched" ? (
          <Swatch hex={match.color.hex} size={54} />
        ) : (
          <span className="invoice-swatch-unknown" aria-hidden="true" />
        )}
        <div className="invoice-identity">
          <strong>{identity(line)}</strong>
          <span>{detail(line)}</span>
        </div>
      </div>
      <p className="invoice-count">{count(line, currency)}</p>
    </article>
  );
}

function eyebrow(line: InvoiceLine): string {
  if (line.match.kind === "matched") return "Matched";
  if (line.match.kind === "not_filament") return "Not filament";
  return [line.color, line.net_grams ? weight(line.net_grams) : null].filter(Boolean).join(" · ") || "Unmatched";
}

const colorName = (color: InvoiceColor) => [color.filament, color.color].filter(Boolean).join(" · ");

function identity(line: InvoiceLine): string {
  if (line.match.kind === "matched") return colorName(line.match.color);
  return line.match.kind === "not_filament" ? line.name : "To be chosen";
}

const boughtAs = { refill: "Refill", spool: "Spool" };

function detail(line: InvoiceLine): string {
  if (line.match.kind === "not_filament") return line.detail ?? "Not added";
  if (line.match.kind !== "matched") return `${line.name} · Unmatched · AMS will skip until chosen`;
  return matchedDetail(line, line.match.color);
}

function matchedDetail(line: InvoiceLine, color: InvoiceColor): string {
  const parts = [color.filament, line.code, line.bought_as ? boughtAs[line.bought_as] : null];
  return [...parts, line.net_grams ? weight(line.net_grams) : null].filter(Boolean).join(" · ");
}

/**
 * "2 per pack × 2 packs = 4 spools · USD 72.00 net · USD 18.00 per spool", "1 spool · …" for single
 * spools, or "2 × USD 12.00 · Excluded from import" for a line that is not filament.
 */
function count(line: InvoiceLine, currency: string | null): string {
  if (line.match.kind === "not_filament") {
    return `${line.quantity} × ${money(line.total / line.quantity, currency)} · Excluded from import`;
  }
  const each = line.gift ? "Gift" : `${money(line.price_each ?? 0, currency)} per spool`;
  return [spoolsOf(line), `${money(line.total, currency)} net`, each].join(" · ");
}

function spoolsOf({ pack, quantity, spools }: InvoiceLine): string {
  // Only a bundle leaves its spools unstated, and a bundle is a `BundleCard`.
  const added = counted(spools ?? 0, "spool", "spools");
  return pack !== null && pack > 1 ? `${pack} per pack × ${counted(quantity, "pack", "packs")} = ${added}` : added;
}
