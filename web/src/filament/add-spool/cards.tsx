import type { Dispatch, InputHTMLAttributes, SetStateAction } from "react";
import { materialName } from "../../material";
import { Chip } from "../catalog/filters";
import type { Color, Filament } from "../data/catalog";
import { weight } from "../data/format";
import { type BoughtAs, HOLDING } from "../data/spools";
import { useFilamentCapabilities } from "../host";
import { Link } from "../link";
import { Swatch } from "../swatch";
import { emptySpool, type Form, type Sized, sizesOf, withBoughtAs, withSize } from "./form";

type Editing = { form: Form; setForm: Dispatch<SetStateAction<Form>> };

/** A labeled field as the design draws it: the label above, in capitals. */
function Field({ label, wide, ...props }: { label: string; wide?: boolean } & InputHTMLAttributes<HTMLInputElement>) {
  return (
    <label className={wide ? "spool-field wide" : "spool-field"}>
      <span>{label}</span>
      <input {...props} />
    </label>
  );
}

/** The color being added, and a way back to choose another. */
export function FilamentCard({
  filament,
  color,
  change,
}: {
  filament: Filament;
  color: Color;
  change?: string | undefined;
}) {
  const meta = [`${filament.brand.name} ${filament.name}`, materialName(filament.material)];
  if (filament.diameters.length) meta.push(`${filament.diameters.join(" / ")} mm`);
  return (
    <section className="add-card add-filament" aria-label="Filament">
      <Swatch hex={color.hex} hexes={color.hexes} size={40} />
      <div>
        <p className="name">{color.name}</p>
        <p className="meta">{meta.join(" · ")}</p>
      </div>
      <Link className="change" href={change ?? `/filament/catalog/${encodeURIComponent(filament.id)}`}>
        Change
      </Link>
    </section>
  );
}

const boughtAs: { value: BoughtAs; label: string }[] = [
  { value: "spool", label: "Spool" },
  { value: "cardboard", label: "Cardboard spool" },
  { value: "refill", label: "Refill" },
];

/**
 * The size it was sold in, and how it was bought, which never changes afterwards. `source` names
 * where the empty spool's weight comes from: the catalog, unless a custom spool says otherwise.
 */
export function SizeCard({
  color,
  form,
  setForm,
  source = "the catalog",
}: Editing & { color: Sized; source?: string }) {
  const sizes = sizesOf(color);
  const empty = emptySpool(form, color);
  return (
    <section className="add-card" aria-labelledby="size-title">
      <h2 id="size-title">Size</h2>
      {sizes.length ? (
        // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
        <div className="add-chips" role="group" aria-label="Size">
          {sizes.map((size, index) => (
            <Chip
              key={`${size.weight} ${size.diameter} ${size.refill}`}
              on={form.size === index}
              onClick={() => setForm((current) => withSize(current, color, index))}
            >
              {sizes.some((other) => other.diameter !== size.diameter)
                ? `${weight(size.weight)} · ${size.diameter} mm`
                : weight(size.weight)}
            </Chip>
          ))}
        </div>
      ) : null}
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row. */}
      <div className="add-chips" role="group" aria-labelledby="bought-as">
        <span id="bought-as">Purchased as</span>
        {boughtAs.map((option) => (
          <Chip
            key={option.value}
            on={form.boughtAs === option.value}
            onClick={() => setForm((current) => withBoughtAs(current, color, option.value))}
          >
            {option.label}
          </Chip>
        ))}
      </div>
      {empty !== null ? (
        <p className="hint">
          Empty spool {weight(empty)}, from {source}. Change it if yours differs.
        </p>
      ) : null}
    </section>
  );
}

/**
 * How many, how much, and where it was bought. A spool from a printer's slot (`place` set) is one
 * spool, so it asks what is left instead of how many, and shows the slot it is in.
 */
export function ThisSpoolCard({ form, setForm, place }: Editing & { place?: string | undefined }) {
  const bind = (key: keyof Form) => ({
    value: String(form[key]),
    onChange: (event: { target: { value: string } }) =>
      setForm((current) => ({ ...current, [key]: event.target.value })),
  });
  return (
    <section className="add-card" aria-labelledby="this-spool-title">
      <h2 id="this-spool-title">This spool</h2>
      <div className="add-fields">
        {place === undefined ? (
          // A spool with an RFID tag is one spool.
          <Field label="How many" inputMode="numeric" {...bind("count")} readOnly={form.rfid !== null} />
        ) : (
          <Field label="Remaining now" inputMode="decimal" {...bind("remaining")} />
        )}
        <Field label="Starting weight" inputMode="decimal" {...bind("starting")} />
        <Field label="Place" wide value={place ?? form.pickedSlot ?? HOLDING} readOnly />
        <Field label="Purchased from" {...bind("seller")} />
        <Field label="Purchase order number" {...bind("orderNumber")} />
        <Field label="Price" inputMode="decimal" {...bind("price")} />
        <Field label="Purchased on" type="date" {...bind("bought")} />
        <Field label="Lot" placeholder="Optional" {...bind("lot")} />
      </div>
    </section>
  );
}

/**
 * The NFC tag stuck on the spool, if it has one, and the RFID tag a printer read (Figma 269:2655).
 * Without a slot, `onPickTag` opens Link an RFID tag to use a tag an AMS reads now.
 */
export function TagsCard({ form, setForm, onPickTag }: Editing & { onPickTag?: (() => void) | undefined }) {
  const { printers } = useFilamentCapabilities();
  return (
    <section className="add-card" aria-labelledby="tags-title">
      <h2 id="tags-title">Tags</h2>
      <div className="add-fields">
        <Field
          label="NFC tag"
          placeholder="Type its ID"
          value={form.nfc}
          onChange={(event) => setForm((current) => ({ ...current, nfc: event.target.value }))}
        />
        {printers ? <Field label="RFID tag" value={form.rfid?.value ?? "None"} readOnly /> : null}
      </div>
      {printers && onPickTag ? (
        <button type="button" className="add-tag-pick" onClick={onPickTag}>
          Use a tag from an AMS…
        </button>
      ) : null}
      <p className="hint">
        The QR label is added for you. A USB NFC reader that types the tag ID works in this field too.
      </p>
    </section>
  );
}
