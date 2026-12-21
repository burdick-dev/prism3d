import { counted, weight } from "../data/format";
import { type InvoiceColor, type InvoiceLine, money } from "../data/invoice";
import { useFilamentCapabilities } from "../host";
import { Swatch } from "../swatch";
import type { Screen } from "./edits";

export const twoDigits = (at: number) => String(at + 1).padStart(2, "0");

type Props = { at: number; line: InvoiceLine; currency: string | null; onScreen: (screen: Screen) => void };

/**
 * One line of the review (Figma 729:235): what it is, what it adds, what it costs, and what can be
 * changed about it. A bundle is a `BundleCard`.
 */
export function LineCard({ at, line, currency, onScreen }: Props) {
  const withPrinters = useFilamentCapabilities().printers;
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
          <span>{detail(line, withPrinters)}</span>
        </div>
      </div>
      <p className="invoice-count">{count(line, currency)}</p>
      <div className="invoice-actions">
        {actions[match.kind].map(([text, kind, style]) => (
          <button key={kind} type="button" className={style} onClick={() => onScreen({ kind, at })}>
            {text}
          </button>
        ))}
      </div>
    </article>
  );
}

type Action = [string, "match" | "counts" | "line-kind", string];

const actions: Record<InvoiceLine["match"]["kind"], Action[]> = {
  matched: [
    ["Change match", "match", "pill secondary"],
    ["Edit count", "counts", "pill secondary"],
  ],
  unmatched: [
    ["Choose filament", "match", "pill secondary"],
    ["Edit count", "counts", "link"],
    ["Change line kind", "line-kind", "link"],
  ],
  not_filament: [["Change line kind", "line-kind", "link"]],
  bundle: [],
};

function eyebrow(line: InvoiceLine): string {
  if (line.match.kind === "matched") return "Matched";
  if (line.match.kind === "not_filament") return "Not filament";
  return [line.color, line.net_grams ? weight(line.net_grams) : null].filter(Boolean).join(" · ") || "Unmatched";
}

export const colorName = (color: InvoiceColor) => [color.filament, color.color].filter(Boolean).join(" · ");

export function identity(line: InvoiceLine): string {
  if (line.match.kind === "matched") return colorName(line.match.color);
  return line.match.kind === "not_filament" ? line.name : "To be chosen";
}

const boughtAs = { refill: "Refill", spool: "Spool" };

function detail(line: InvoiceLine, withPrinters: boolean): string {
  if (line.match.kind === "not_filament") return line.detail ?? "Not added";
  if (line.match.kind !== "matched") {
    return `${line.name} · Unmatched${withPrinters ? " · AMS will skip until chosen" : ""}`;
  }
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
