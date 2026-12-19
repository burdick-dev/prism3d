import { type Filament, getFilament } from "../data/catalog";
import { counted } from "../data/format";
import { type InvoiceColor, type InvoiceLine, money } from "../data/invoice";
import { useLoad } from "../data/use-catalog";
import { Swatch } from "../swatch";
import { type Edit, isFilament } from "./edits";
import { Columns } from "./intake";
import { colorName, identity, twoDigits } from "./line-card";

export type LineScreenProps = {
  at: number;
  /** The line as reviewed, with the changes so far. */
  line: InvoiceLine;
  /** The line as the file gave it. */
  original: InvoiceLine;
  currency: string | null;
  onApply: (edit: Edit) => void;
  onClose: () => void;
};

const choiceOf = (filament: Filament) => (color: Filament["colors"][number]) => ({
  id: color.id,
  filament_id: filament.id,
  brand: filament.brand.name,
  filament: filament.name,
  material: filament.material,
  color: color.name,
  hex: color.hex,
});

/** What the options are read for: a matched line's filament, or the file's candidates. */
const optionsKey = (original: InvoiceLine) =>
  original.match.kind === "matched"
    ? `invoice filament ${original.match.color.filament_id}`
    : `invoice candidates ${candidatesOf(original).map((color) => color.id)}`;

const candidatesOf = (line: InvoiceLine) => ("candidates" in line.match ? line.match.candidates : []);

/** A matched line offers its filament's other colors; any other line, the file's candidates. */
async function optionsFor(original: InvoiceLine): Promise<InvoiceColor[]> {
  if (original.match.kind !== "matched") return candidatesOf(original);
  const page = await getFilament(original.match.color.filament_id);
  return page ? page.filament.colors.map(choiceOf(page.filament)) : [];
}

/** Choose filament (Figma 729:242, 729:244): the catalog colors the line could be. */
export function ChooseFilament({ at, line, original, onApply, onClose }: LineScreenProps) {
  const { value: options, error } = useLoad(optionsKey(original), () => optionsFor(original));
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-match">
          <h2 id="invoice-match">Line {twoDigits(at)} · Match</h2>
          <Options options={options} failed={Boolean(error)} onChoose={(color) => onApply({ color })} />
          {/* A line the file matched has no later: its match stays until another is chosen. */}
          <ScreenActions
            later={original.match.kind === "matched" ? null : () => onApply({ color: null })}
            onClose={onClose}
          />
        </section>
      }
      context={
        <section className="invoice-card" aria-labelledby="invoice-selected">
          <h2 id="invoice-selected">Selected line</h2>
          <strong>{identity(line)}</strong>
          <p className="invoice-note">
            Choose a catalog result to apply it. Matching does not change the line total or unit count.
          </p>
        </section>
      }
    />
  );
}

type ReadOptionsProps = {
  options: InvoiceColor[] | null;
  failed: boolean;
  onChoose: (color: InvoiceColor) => void;
};

/** The colors to match, once read; none, or a catalog that could not be read, is said plainly. */
function Options({ options, failed, onChoose }: ReadOptionsProps) {
  if (failed) return <p role="alert">The catalog couldn’t be read. Cancel, then try again.</p>;
  if (options?.length === 0) return <p className="invoice-note">The catalog has no likely match.</p>;
  return <ColorOptions options={options ?? []} name={colorName} hint="Use this match" onChoose={onChoose} />;
}

type OptionsProps = {
  options: InvoiceColor[];
  name: (color: InvoiceColor) => string;
  hint?: string;
  onChoose: (color: InvoiceColor) => void;
};

/** Catalog colors to choose one of, each a button. */
export function ColorOptions({ options, name, hint, onChoose }: OptionsProps) {
  return (
    <ul className="invoice-options">
      {options.map((color) => (
        <li key={color.id}>
          <button type="button" className="invoice-option" onClick={() => onChoose(color)}>
            <Swatch hex={color.hex} size={hint ? 40 : 24} />
            <span className="invoice-identity">
              <strong>{name(color)}</strong>
              {hint ? <span>{hint}</span> : null}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** Choose later, when there is a choice to undo, and Cancel. */
export function ScreenActions({ later, onClose }: { later: (() => void) | null; onClose: () => void }) {
  return (
    <div className="invoice-actions">
      {later ? (
        <button type="button" className="pill secondary" onClick={later}>
          Choose later
        </button>
      ) : null}
      <button type="button" className="link" onClick={onClose}>
        Cancel
      </button>
    </div>
  );
}

/** What the line adds once it is filament, or that it adds nothing once it is not. */
function ifChanged(line: InvoiceLine, currency: string | null): [string, string] {
  if (isFilament(line)) return ["If excluded", "Nothing is added, and its price leaves the total."];
  const spools = counted((line.pack ?? 1) * line.quantity, "unmatched spool", "unmatched spools");
  return ["If included", `${spools} · ${money(line.total, currency)}. You can choose its filament after import.`];
}

/** Change line kind (Figma 729:248): filament the reader left out, or a line that is not filament. */
export function ChangeKind({ at, line, currency, onApply, onClose }: LineScreenProps) {
  const [title, text] = ifChanged(line, currency);
  const each = money(line.total / line.quantity, currency);
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-kind">
          <p className="invoice-eyebrow">
            Line {twoDigits(at)} / {line.quantity} × {each}
          </p>
          <h2 id="invoice-kind">{line.name}</h2>
          <p>
            {isFilament(line)
              ? "This line is added as filament. Leave it out if it is not a spool."
              : "Not filament is excluded. Turn the line on if the reader classified an actual spool incorrectly."}
          </p>
          <div className="invoice-actions">
            <button type="button" className="pill secondary" onClick={() => onApply({ filament: true })}>
              Treat as filament
            </button>
            <button type="button" className="pill secondary" onClick={() => onApply({ filament: false })}>
              Not filament
            </button>
            <button type="button" className="link" onClick={onClose}>
              Cancel
            </button>
          </div>
        </section>
      }
      context={
        <section className="invoice-card" aria-labelledby="invoice-if">
          <h2 id="invoice-if">{title}</h2>
          <p>{text}</p>
        </section>
      }
    />
  );
}
