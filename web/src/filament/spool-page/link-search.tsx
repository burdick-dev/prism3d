import { type FormEvent, useId, useState } from "react";
import { Banner } from "../../ui";
import { FilamentCombobox } from "../add-spool/filament-combobox";
import type { Color } from "../data/catalog";
import { getChosenLink, type Suggestion } from "../data/linking";
import type { Spool } from "../data/spools";
import { useFilament } from "../data/use-catalog";
import { Swatch } from "../swatch";
import { SpoolDialog } from "./dialog";
import "./link-dialog.css";

/**
 * Link to the catalog for a custom spool no catalog colour matched (Figma 321:3152): find its
 * filament, choose its colour, and Next reads the values that differ for Link to the catalog.
 */
export function LinkSearch({
  spool,
  onNext,
  onClose,
}: {
  spool: Spool;
  onNext: (found: Suggestion) => void;
  onClose: () => void;
}) {
  const [filament, setFilament] = useState<{ id: string; name: string | null } | null>(null);
  const [color, setColor] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const colorName = spool.color?.name ?? "Unknown color";
  const detail = [spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : null, colorName, "custom spool"]
    .filter(Boolean)
    .join(" · ");
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!color) return;
    setBusy(true);
    const found = await getChosenLink(spool.number, color);
    setBusy(false);
    if (!found.ok) return setError(found.error);
    onNext(found.value);
  };
  return (
    <SpoolDialog
      title={`Link #${spool.number} ${colorName} to the catalog`}
      detail={detail}
      className="link-dialog"
      onClose={onClose}
    >
      <form className="link-form" onSubmit={submit} noValidate>
        <p className="spool-note">
          No catalog colour matched this spool on its own. Find its filament, then choose its colour.
        </p>
        <FilamentCombobox
          chosen={filament?.id ?? ""}
          name={filament?.name ?? null}
          offerBlank={false}
          onStart={(start) => {
            if (start.kind !== "filament") return;
            setFilament({ id: start.id, name: null });
            setColor(null);
          }}
        />
        {filament ? <Colours filament={filament.id} chosen={color} onChoose={setColor} /> : null}
        <p className="spool-note">
          Next you choose, for each value that differs, whether to keep this spool’s or the catalog’s.
        </p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={!color || busy}>
            Next
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}

/** The chosen filament's colours: radio, swatch, name and hex, nothing picked at first. */
function Colours({
  filament,
  chosen,
  onChoose,
}: {
  filament: string;
  chosen: string | null;
  onChoose: (id: string) => void;
}) {
  const { page, error } = useFilament(filament);
  const label = useId();
  if (error) return <Banner>{error}</Banner>;
  if (!page) return null;
  return (
    <div className="link-colours" role="radiogroup" aria-labelledby={label}>
      <span id={label} className="link-colours-label">
        Colour
      </span>
      {page.filament.colors.map((color: Color) => (
        <label key={color.id} className="link-colour">
          <input type="radio" name="link-colour" checked={chosen === color.id} onChange={() => onChoose(color.id)} />
          <Swatch hex={color.hex} hexes={color.hexes} size={16} />
          <span className="link-colour-name">{color.name}</span>
          <span className="link-colour-hex">{color.hex ? `#${color.hex.replace(/^#/, "").toUpperCase()}` : ""}</span>
        </label>
      ))}
    </div>
  );
}
