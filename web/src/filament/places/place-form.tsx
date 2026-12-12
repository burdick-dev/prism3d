import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { Chip } from "../catalog/filters";
import { addPlace, deletePlace, editPlace, type PlaceCard, type PlaceForm, type StoredKind } from "../data/places";
import { SpoolDialog } from "../spool-page/dialog";

/** What Edit place needs of the place it edits. */
export type Editable = Pick<PlaceCard, "id" | "name" | "kind" | "columns" | "rows" | "dehumidifier">;

const KINDS: [StoredKind, string][] = [
  ["shelf", "Shelf"],
  ["cabinet", "Cabinet"],
  ["dryer", "Dryer"],
];

const storedKind = (kind: PlaceCard["kind"] | undefined): StoredKind =>
  kind === "cabinet" || kind === "dryer" ? kind : "shelf";

const ADD = "Somewhere you keep spools. AMS units and external holders come from what your printers report.";
const RENAME = "An AMS keeps its kind and positions. Only its name changes.";

const titleOf = (place: Editable | null) =>
  place ? `${place.kind === "ams" ? "Rename" : "Edit"} ${place.name}` : "Add a place";

/** A whole number typed in a field, or null when it is not one or too long to be exact. */
function whole(text: string): number | null {
  const number = /^\d+$/.test(text.trim()) ? Number(text) : Number.NaN;
  return Number.isSafeInteger(number) ? number : null;
}

/** The form as it is sent, or why it cannot be. An AMS only changes its name. */
function formOf(
  fields: { name: string; kind: StoredKind; columns: string; rows: string; dehumidifier: boolean },
  adding: boolean,
  ams: boolean,
): PlaceForm | string {
  const form: PlaceForm = { name: fields.name, kind: adding ? fields.kind : undefined };
  if (ams) return { name: fields.name };
  if (fields.kind === "dryer") return form;
  const columns = whole(fields.columns);
  const rows = whole(fields.rows);
  if (columns === null || rows === null) return "Enter the columns and rows as whole numbers.";
  return { ...form, columns, rows, dehumidifier: fields.kind === "cabinet" ? fields.dehumidifier : undefined };
}

/**
 * Add a place, or edit one (Figma 237:3918): a shelf or cabinet is columns side by side, each
 * with rows; a cabinet can have an active dehumidifier; a dryer has neither. A place's kind is
 * chosen when it is added. An AMS is only renamed: its kind and positions come from its printer.
 */
export function PlaceDialog({
  place,
  onSaved,
  onDeleted = onSaved,
  onClose,
}: {
  /** The place being edited; none adds one. */
  place: Editable | null;
  onSaved: () => void;
  /** After Delete place; the same as `onSaved` unless the page shows only this place. */
  onDeleted?: () => void;
  onClose: () => void;
}) {
  const [name, setName] = useState(place?.name ?? "");
  const [kind, setKind] = useState<StoredKind>(storedKind(place?.kind));
  const [columns, setColumns] = useState(String(place?.columns ?? 1));
  const [rows, setRows] = useState(String(place?.rows ?? 1));
  const [dehumidifier, setDehumidifier] = useState(place?.dehumidifier ?? false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const ams = place?.kind === "ams";
  const finish = (saved: { ok: true } | { ok: false; error: string }, done = onSaved) => {
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    done();
    onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const form = formOf({ name, kind, columns, rows, dehumidifier }, place === null, ams);
    if (typeof form === "string") return setError(form);
    setBusy(true);
    finish(place ? await editPlace(place.id, form) : await addPlace(form));
  };
  // A save on its way finishes in this dialog, so it cannot close a dialog opened after it.
  const close = () => {
    if (!busy) onClose();
  };
  const remove = async () => {
    if (!place) return;
    setBusy(true);
    finish(await deletePlace(place.id), onDeleted);
  };
  return (
    <SpoolDialog title={titleOf(place)} detail={ams ? RENAME : ADD} className="place-dialog" onClose={close}>
      <form className="spool-form" onSubmit={submit} noValidate>
        {place ? null : (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
          <div className="spool-reason" role="group" aria-label="Kind">
            <span>Kind</span>
            {KINDS.map(([value, label]) => (
              <Chip key={value} on={kind === value} onClick={() => setKind(value)}>
                {label}
              </Chip>
            ))}
          </div>
        )}
        <label>
          <span>Name</span>
          <input value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        {kind === "dryer" || ams ? null : (
          <div className="spool-form-row">
            <label>
              <span>Columns</span>
              <input inputMode="numeric" value={columns} onChange={(event) => setColumns(event.target.value)} />
            </label>
            <label>
              <span>Rows</span>
              <input inputMode="numeric" value={rows} onChange={(event) => setRows(event.target.value)} />
            </label>
          </div>
        )}
        {kind === "cabinet" ? (
          <label className="place-check">
            <input type="checkbox" checked={dehumidifier} onChange={(event) => setDehumidifier(event.target.checked)} />
            It has an active dehumidifier
          </label>
        ) : null}
        {ams ? null : (
          <p className="spool-note">
            Columns stand side by side, like bookcases, and each has rows. Making a place smaller is refused while
            spools sit in the columns or rows it would remove. A dryer has no columns or rows.
          </p>
        )}
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          {place ? (
            <button type="button" className="pill secondary danger" disabled={busy} onClick={remove}>
              Delete place
            </button>
          ) : null}
          <button type="button" className="pill secondary" disabled={busy} onClick={close}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? "Saving…" : place ? "Save" : "Add place"}
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}
