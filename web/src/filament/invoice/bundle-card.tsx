import { counted } from "../data/format";
import { type InvoiceLine, money } from "../data/invoice";
import { WithPrinters } from "../frame";
import { Swatch } from "../swatch";
import { colorOnly } from "./color-screen";
import { colorAt, type Edit, type Screen } from "./edits";
import { twoDigits } from "./line-card";

type Props = {
  at: number;
  /** The bundle as reviewed, with its count so far. */
  line: InvoiceLine;
  edit: Edit | undefined;
  currency: string | null;
  open: boolean;
  onOpen: () => void;
  onScreen: (screen: Screen) => void;
};

/**
 * A bundle whose colors the receipt doesn't name (Figma 785:6581, 785:6582): one row per spool,
 * each opening Choose a color, and its count, from the name or entered. One bundle is open at a
 * time; the others show their name and count.
 */
export function BundleCard(props: Props) {
  return props.open ? <OpenBundle {...props} /> : <ClosedBundle {...props} />;
}

const spoolsText = (line: InvoiceLine) =>
  line.spools === null ? "How many spools?" : counted(line.spools, "spool", "spools");

function ClosedBundle({ at, line, onOpen }: Props) {
  return (
    <article className="invoice-line invoice-bundle" data-kind="bundle" aria-label={`Line ${twoDigits(at)}`}>
      <button type="button" className="invoice-eyebrow invoice-bundle-toggle" aria-expanded={false} onClick={onOpen}>
        {twoDigits(at)} / Bundle ›
      </button>
      <strong>{line.name}</strong>
      <span className="invoice-note">{spoolsText(line)}</span>
    </article>
  );
}

function explain(line: InvoiceLine, edit: Edit | undefined): string {
  if (line.pack === null)
    return "No count was printed on the receipt. Enter the number in this pack before choosing colors.";
  const named = edit?.pack === undefined ? `The name suggests ${counted(line.pack, "spool", "spools")}. ` : "";
  return `${named}The total is shared evenly, free spools included.`;
}

function OpenBundle({ at, line, edit, currency, onScreen }: Props) {
  const asked = line.pack === null;
  return (
    <article className="invoice-line invoice-bundle" data-kind="bundle" aria-label={`Line ${twoDigits(at)}`}>
      <p className="invoice-eyebrow">
        {twoDigits(at)} / Bundle · Qty {line.quantity}
      </p>
      <strong className="invoice-bundle-name">{line.name}</strong>
      <p className="invoice-bundle-total">
        <span>{spoolsText(line)}</span>
        <span>{money(line.total, currency)} total</span>
      </p>
      <p className="invoice-note">{explain(line, edit)}</p>
      <PricePerSpool line={line} currency={currency} />
      <button
        type="button"
        className={`pill ${asked ? "primary" : "secondary"} invoice-count-button`}
        onClick={() => onScreen({ kind: "bundle-count", at })}
      >
        {asked ? "Enter count" : "Change count"}
      </button>
      <Spools at={at} spools={line.spools ?? 0} edit={edit} onScreen={onScreen} />
    </article>
  );
}

function PricePerSpool({ line, currency }: { line: InvoiceLine; currency: string | null }) {
  if (line.price_each === null) return null;
  return (
    <dl className="invoice-fields">
      <div>
        <dt>Price per spool</dt>
        <dd>{money(line.price_each, currency)}</dd>
      </div>
    </dl>
  );
}

type SpoolsProps = { at: number; spools: number; edit: Edit | undefined; onScreen: (screen: Screen) => void };

function Spools({ at, spools, edit, onScreen }: SpoolsProps) {
  if (!spools) return null;
  return (
    <>
      <ol className="invoice-bundle-spools">
        {Array.from({ length: spools }, (_, spot) => (
          // A row is the spool in that place; its color is the person's choice for that place.
          <SpoolRow key={spot} spot={spot} edit={edit} onChoose={() => onScreen({ kind: "color", at, spot })} />
        ))}
      </ol>
      <p className="invoice-note">
        Leave a color unchosen to match it later on the spool page.
        <WithPrinters> AMS skips it until then.</WithPrinters>
      </p>
    </>
  );
}

function SpoolRow({ spot, edit, onChoose }: { spot: number; edit: Edit | undefined; onChoose: () => void }) {
  const color = colorAt(edit, spot);
  const name = color ? colorOnly(color) : "To be chosen";
  return (
    <li>
      <button
        type="button"
        className="invoice-bundle-spool"
        aria-label={`Spool ${spot + 1}: ${name}. Choose a color`}
        onClick={onChoose}
      >
        <span className="invoice-bundle-spot">{spot + 1}</span>
        <Swatch hex={color?.hex ?? null} size={24} />
        <span className="invoice-bundle-color">{name}</span>
        <span className="invoice-bundle-choose">Choose ›</span>
      </button>
    </li>
  );
}
