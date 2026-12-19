import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { Banner } from "../../ui";
import { FilamentCombobox } from "../add-spool/filament-combobox";
import type { Color } from "../data/catalog";
import { getChosenLink, type Suggestion } from "../data/linking";
import { nameOf } from "../data/spool-names";
import type { Spool } from "../data/spools";
import { useFilament } from "../data/use-catalog";
import { Swatch } from "../swatch";
import { SpoolDialog } from "./dialog";
import "./link-dialog.css";

/**
 * Link to the catalog for a custom spool no catalog color matched (Figma 321:3152): find its
 * filament, choose its color, and Next reads the values that differ for Link to the catalog.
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
  // Each Next, color change and closing starts a new attempt; a reply for an older one is dropped.
  const attempt = useRef(0);
  useEffect(
    () => () => {
      attempt.current += 1;
    },
    [],
  );
  const choose = (id: string | null) => {
    attempt.current += 1;
    setBusy(false);
    setColor(id);
  };
  const colorName = spool.color?.name ?? "Unknown color";
  const detail = [spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : null, colorName, "custom spool"]
    .filter(Boolean)
    .join(" · ");
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!color) return;
    const mine = ++attempt.current;
    setBusy(true);
    const found = await getChosenLink(spool.code, color);
    if (mine !== attempt.current) return;
    setBusy(false);
    if (!found.ok) return setError(found.error);
    onNext(found.value);
  };
  return (
    <SpoolDialog
      title={`Link spool ${nameOf(spool)} to the catalog`}
      detail={detail}
      className="link-dialog"
      onClose={onClose}
    >
      <form className="link-form" onSubmit={submit} noValidate>
        <p className="spool-note">
          No catalog color matched this spool on its own. Find its filament, then choose its color.
        </p>
        <FilamentCombobox
          chosen={filament?.id ?? ""}
          name={filament?.name ?? null}
          offerBlank={false}
          onStart={(start) => {
            if (start.kind !== "filament") return;
            setFilament({ id: start.id, name: null });
            choose(null);
          }}
        />
        {filament ? <Colors filament={filament.id} chosen={color} onChoose={choose} /> : null}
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

/** The chosen filament's colors: radio, swatch, name and hex, nothing picked at first. */
export function Colors({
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
    <div className="link-colors" role="radiogroup" aria-labelledby={label}>
      <span id={label} className="link-colors-label">
        Color
      </span>
      {page.filament.colors.map((color: Color) => (
        <label key={color.id} className="link-color">
          <input type="radio" name="link-color" checked={chosen === color.id} onChange={() => onChoose(color.id)} />
          <Swatch hex={color.hex} hexes={color.hexes} size={16} />
          <span className="link-color-name">{color.name}</span>
          <span className="link-color-hex">{color.hex ? `#${color.hex.replace(/^#/, "").toUpperCase()}` : ""}</span>
        </label>
      ))}
    </div>
  );
}
