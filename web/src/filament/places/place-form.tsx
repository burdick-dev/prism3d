import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { Chip } from "../catalog/filters";
import { addPlace, deletePlace, editPlace, type PlaceCard, type PlaceForm, type StoredKind } from "../data/places";
import { type Grid, gridOf } from "../data/spots";
import { useFilamentCapabilities } from "../host";
import { SpoolDialog } from "../spool-page/dialog";

/** What Edit place needs of the place it edits. */
export type Editable = Pick<PlaceCard, "code" | "name" | "kind" | "columns" | "rows" | "dehumidifier">;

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

type GridDraft = { enabled: boolean; columns: string; rows: string };

function initialGrid(place: Editable | null): GridDraft {
  const grid = place && gridOf(place);
  return { enabled: grid !== null, columns: String(grid?.columns ?? 2), rows: String(grid?.rows ?? 2) };
}

/** Why the form cannot be sent or was refused; `code` names a problem found here. */
type Refusal = { code?: "not_whole" | "too_few"; error: string };

function checkedGrid(grid: GridDraft): Grid | Refusal {
  if (!grid.enabled) return { columns: 1, rows: 1 };
  const columns = whole(grid.columns);
  const rows = whole(grid.rows);
  if (columns === null || rows === null)
    return { code: "not_whole", error: "Enter the columns and rows as whole numbers." };
  return (
    gridOf({ columns, rows }) ?? { code: "too_few", error: "Choose at least two spots or turn off columns and rows." }
  );
}

/** The form as it is sent, or why it cannot be. An AMS only changes its name. */
function formOf(
  fields: { name: string; kind: StoredKind; grid: GridDraft; dehumidifier: boolean },
  adding: boolean,
  ams: boolean,
): PlaceForm | Refusal {
  const form: PlaceForm = { name: fields.name, kind: adding ? fields.kind : undefined };
  if (ams) return { name: fields.name };
  if (fields.kind === "dryer") return form;
  const grid = checkedGrid(fields.grid);
  if ("error" in grid) return grid;
  return { ...form, ...grid, dehumidifier: fields.kind === "cabinet" ? fields.dehumidifier : undefined };
}

function GridFields({ grid, change }: { grid: GridDraft; change: (grid: GridDraft) => void }) {
  return (
    <>
      <label className="place-check">
        <input
          type="checkbox"
          checked={grid.enabled}
          onChange={(event) => change({ ...grid, enabled: event.target.checked })}
        />
        Divide into columns and rows
      </label>
      {grid.enabled ? (
        <>
          <div className="spool-form-row">
            <label>
              <span>Columns</span>
              <input
                inputMode="numeric"
                value={grid.columns}
                onChange={(event) => change({ ...grid, columns: event.target.value })}
              />
            </label>
            <label>
              <span>Rows</span>
              <input
                inputMode="numeric"
                value={grid.rows}
                onChange={(event) => change({ ...grid, rows: event.target.value })}
              />
            </label>
          </div>
          <p className="spool-note">
            Columns stand side by side, like bookcases, and each has rows. You can’t remove a spot where a spool sits or
            has its home.
          </p>
        </>
      ) : null}
    </>
  );
}

/**
 * Add a place, or edit one (Figma 237:3918): a shelf or cabinet can have a grid;
 * a cabinet can have a dehumidifier; a dryer has neither. A place's kind is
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
  const [grid, setGrid] = useState(() => initialGrid(place));
  const [dehumidifier, setDehumidifier] = useState(place?.dehumidifier ?? false);
  const [error, setError] = useState<Refusal | null>(null);
  const [busy, setBusy] = useState(false);
  const ams = place?.kind === "ams";
  const detail = useFilamentCapabilities().printers ? ADD : "Somewhere you keep spools.";
  const changeKind = (next: StoredKind) => {
    setKind(next);
    setError(null);
  };
  const changeGrid = (next: GridDraft) => {
    setGrid(next);
    setError(null);
  };
  const finish = (saved: { ok: true } | { ok: false; error: string }, done = onSaved) => {
    setBusy(false);
    if (!saved.ok) return setError({ error: saved.error });
    done();
    onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const form = formOf({ name, kind, grid, dehumidifier }, place === null, ams);
    if ("error" in form) return setError(form);
    setBusy(true);
    finish(place ? await editPlace(place.code, form) : await addPlace(form));
  };
  // A save on its way finishes in this dialog, so it cannot close a dialog opened after it.
  const close = () => {
    if (!busy) onClose();
  };
  const remove = async () => {
    if (!place) return;
    setBusy(true);
    finish(await deletePlace(place.code), onDeleted);
  };
  return (
    <SpoolDialog title={titleOf(place)} detail={ams ? RENAME : detail} className="place-dialog" onClose={close}>
      <form className="spool-form" onSubmit={submit} noValidate>
        {place ? null : (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
          <div className="spool-reason" role="group" aria-label="Kind">
            <span>Kind</span>
            {KINDS.map(([value, label]) => (
              <Chip key={value} on={kind === value} onClick={() => changeKind(value)}>
                {label}
              </Chip>
            ))}
          </div>
        )}
        <label>
          <span>Name</span>
          <input value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        {kind === "dryer" || ams ? null : <GridFields grid={grid} change={changeGrid} />}
        {kind === "cabinet" ? (
          <label className="place-check">
            <input type="checkbox" checked={dehumidifier} onChange={(event) => setDehumidifier(event.target.checked)} />
            It has a dehumidifier
          </label>
        ) : null}
        {error ? <Banner code={error.code}>{error.error}</Banner> : null}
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
