import { type FormEvent, useEffect, useState } from "react";
import { Banner } from "../../ui";
import { editDetails, getSpoolValues, type SpoolValues } from "../data/spool-details";
import type { Spool } from "../data/spools";
import { changesOf, type Editing, type Field, resultField, SECTIONS, shownText, textOf } from "./details-form";
import { SpoolDialog } from "./dialog";
import "./edit-details.css";

/** How many data sheet values show before Show all. */
const FIRST_RESULTS = 2;

/**
 * Edit details (Figma 299:2945): the spool's filament, colour, temperatures and data sheet values.
 * A value changed is the spool's own; on a linked spool it says so, with the catalog's value and
 * a way back to it.
 */
export function EditDetails({
  spool,
  onChanged,
  onClose,
}: {
  spool: Spool;
  onChanged: (spool: Spool) => void;
  onClose: () => void;
}) {
  const [loaded, setLoaded] = useState<SpoolValues | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void getSpoolValues(spool.number).then((answer) => {
      if (!live) return;
      if (answer.ok) setLoaded(answer.value);
      else setError(answer.error);
    });
    return () => {
      live = false;
    };
  }, [spool.number]);
  const filament = spool.filament;
  const detail = [
    filament ? `${filament.brand} ${filament.name}` : null,
    filament?.material,
    filament?.diameters.length ? `${filament.diameters.join(" / ")} mm` : null,
    spool.custom ? "custom spool" : "linked to the catalog",
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <SpoolDialog
      title={`Details of #${spool.number} ${spool.color?.name ?? "Unknown color"}`}
      detail={detail}
      className="edit-details"
      onClose={onClose}
    >
      {loaded ? (
        <DetailsForm number={spool.number} loaded={loaded} onChanged={onChanged} onClose={onClose} />
      ) : error ? (
        <Banner>{error}</Banner>
      ) : (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      )}
    </SpoolDialog>
  );
}

function DetailsForm({
  number,
  loaded,
  onChanged,
  onClose,
}: {
  number: number;
  loaded: SpoolValues;
  onChanged: (spool: Spool) => void;
  onClose: () => void;
}) {
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [restored, setRestored] = useState<Set<string>>(new Set());
  const [everything, setEverything] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const editing: Editing = { values: loaded.values, copy: loaded.copy, typed, restored };
  const results = loaded.values.filament.datasheet.map(resultField);
  const shownResults = everything ? results : results.slice(0, FIRST_RESULTS);
  const restore = (key: string) => {
    setRestored((current) => new Set(current).add(key));
    setTyped(({ [key]: _, ...rest }) => rest);
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const checked = changesOf([...SECTIONS.flatMap((section) => section.fields), ...results], editing);
    if (!checked.ok) return setError(checked.error);
    if (Object.keys(checked.changes).length === 0) return onClose();
    setBusy(true);
    const saved = await editDetails(number, checked.changes);
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    onChanged(saved.value);
    onClose();
  };
  const input = (field: Field) => (
    <DetailField
      key={field.key}
      field={field}
      editing={editing}
      hint={!loaded.custom && loaded.yours.includes(field.key) && !restored.has(field.key)}
      onType={(text) => setTyped((current) => ({ ...current, [field.key]: text }))}
      onRestore={() => restore(field.key)}
    />
  );
  return (
    <form className="spool-form details-form" onSubmit={submit} noValidate>
      {SECTIONS.map((section) => (
        <fieldset key={section.title}>
          <legend>{section.title}</legend>
          <div className="details-grid">{section.fields.map(input)}</div>
        </fieldset>
      ))}
      {results.length ? (
        <fieldset>
          <legend>Data sheet values</legend>
          <div className="details-grid">{shownResults.map(input)}</div>
          {results.length > shownResults.length ? (
            <button type="button" className="text-link details-more" onClick={() => setEverything(true)}>
              Show all {results.length} ▸
            </button>
          ) : null}
        </fieldset>
      ) : null}
      <Footer custom={loaded.custom} error={error} busy={busy} onClose={onClose} />
    </form>
  );
}

/** What a change does, why Save failed, and Cancel and Save. */
function Footer({
  custom,
  error,
  busy,
  onClose,
}: {
  custom: boolean;
  error: string | null;
  busy: boolean;
  onClose: () => void;
}) {
  return (
    <>
      {/* Figma 309:2992: a custom spool has no catalog to follow. */}
      <p className="spool-note">
        {custom
          ? "These values are this spool’s own."
          : "A value you change is yours on this spool and shows as yours. The others follow the catalog when it changes."}{" "}
        Print settings are changed on the spool page.
      </p>
      {error ? <Banner>{error}</Banner> : null}
      <div className="spool-actions">
        <button type="button" className="pill secondary" onClick={onClose}>
          Cancel
        </button>
        <button type="submit" className="pill primary" disabled={busy}>
          {busy ? "Saving…" : "Save"}
        </button>
      </div>
    </>
  );
}

/** One value's field, and under a value of the spool's own, the catalog's and a way back to it. */
function DetailField({
  field,
  editing,
  hint,
  onType,
  onRestore,
}: {
  field: Field;
  editing: Editing;
  hint: boolean;
  onType: (text: string) => void;
  onRestore: () => void;
}) {
  const catalog = textOf(field, editing.copy) || "none";
  return (
    <div className="details-field">
      <label>
        <span>{field.label}</span>
        <input value={shownText(field, editing)} placeholder="—" onChange={(event) => onType(event.target.value)} />
      </label>
      {hint ? (
        <p className="details-yours">
          Yours · catalog {catalog} ·{" "}
          <button type="button" className="text-link" onClick={onRestore}>
            Use the catalog’s
          </button>
        </p>
      ) : null}
    </div>
  );
}
