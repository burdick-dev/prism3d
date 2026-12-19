import { type InvoiceColor, type InvoiceLine, money } from "../data/invoice";
import { Columns } from "./intake";
import { ColorOptions, ScreenActions } from "./line-screens";

/** "Prusament ASA": the maker and the filament, without saying the maker twice. */
function productOf(color: InvoiceColor): string {
  return color.filament.startsWith(color.brand) ? color.filament : `${color.brand} ${color.filament}`;
}

export const colorOnly = (color: InvoiceColor) => color.color ?? color.filament;

const candidatesOf = (line: InvoiceLine) => (line.match.kind === "bundle" ? line.match.candidates : []);

function noteOf(candidates: InvoiceColor[], product: string): string {
  if (!candidates.length)
    return "The catalog doesn’t know this bundle’s filament. Choose its color later on the spool page.";
  return `Only ${product} colors are shown. This changes one roll, not its price.`;
}

type Props = {
  spot: number;
  line: InvoiceLine;
  current: InvoiceColor | null;
  currency: string | null;
  onColor: (color: InvoiceColor | null) => void;
  onClose: () => void;
};

/**
 * Choose a color (Figma 785:6589–785:6604): one spool of a bundle, from the bundle's brand and
 * material. Choosing changes one roll, not its price; Choose later leaves it to be chosen.
 */
export function ChooseColor({ spot, line, current, currency, onColor, onClose }: Props) {
  const candidates = candidatesOf(line);
  const product = candidates.length ? productOf(candidates[0]) : line.name;
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-color">
          <p className="invoice-eyebrow">Catalog / {candidates[0]?.material ?? "Bundle"}</p>
          <h2 id="invoice-color">
            Spool {spot + 1} · {product}
          </h2>
          <p className="invoice-note">{noteOf(candidates, product)}</p>
          <ColorOptions options={candidates} name={colorOnly} onChoose={onColor} />
          <ScreenActions later={() => onColor(null)} onClose={onClose} />
        </section>
      }
      context={<SelectedSpool current={current} line={line} currency={currency} />}
    />
  );
}

type SelectedProps = { current: InvoiceColor | null; line: InvoiceLine; currency: string | null };

function SelectedSpool({ current, line, currency }: SelectedProps) {
  return (
    <section className="invoice-card" aria-labelledby="invoice-spool">
      <h2 id="invoice-spool">Selected spool</h2>
      <dl className="invoice-fields">
        <div>
          <dt>Color</dt>
          <dd>{current ? colorOnly(current) : "To be chosen"}</dd>
        </div>
        <div>
          <dt>Price</dt>
          <dd>{line.price_each === null ? "—" : money(line.price_each, currency)}</dd>
        </div>
      </dl>
      <p className="invoice-note">A roll without a color is added with filament to be chosen.</p>
    </section>
  );
}
