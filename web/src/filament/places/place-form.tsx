import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { Chip } from "../catalogue/filters";
import { addPlace, deletePlace, editPlace, type PlaceCard, type StoredKind } from "../data/places";
import { SpoolDialog } from "../spool-page/dialog";

/**
 * Add a place, or edit one (not drawn in Figma; its fields are the ones the place cards show).
 * Storage can sit inside other storage, one level deep, and can say how many spools it holds.
 */
export function PlaceDialog({
  place,
  places,
  onSaved,
  onClose,
}: {
  /** The place being edited; none adds one. */
  place: PlaceCard | null;
  places: PlaceCard[];
  onSaved: () => void;
  onClose: () => void;
}) {
  const [name, setName] = useState(place?.name ?? "");
  const [kind, setKind] = useState<StoredKind>(place?.kind === "dryer" ? "dryer" : "shelf");
  const [parent, setParent] = useState(place?.parent_id ?? "");
  const [capacity, setCapacity] = useState(place?.capacity?.toString() ?? "");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const hasBoxes = place !== null && places.some((other) => other.parent_id === place.id);
  const parents = places.filter(
    (other) => other.kind === "shelf" && other.parent_id === null && other.id !== place?.id,
  );
  const finish = (saved: { ok: true } | { ok: false; error: string }) => {
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    onSaved();
    onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const holds = capacity.trim() ? Number(capacity) : null;
    if (holds !== null && !Number.isInteger(holds))
      return setError("Enter how many spools it holds as a whole number.");
    const form = {
      name,
      kind: place ? undefined : kind,
      parent_id: kind === "shelf" && parent ? parent : null,
      capacity: holds,
    };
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
    finish(await deletePlace(place.id));
  };
  return (
    <SpoolDialog
      title={place ? `Edit ${place.name}` : "Add a place"}
      detail="A shelf, rack, box or cabinet, or a dryer. Printers come from the Printers page."
      className="place-dialog"
      onClose={close}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        <label>
          <span>Name</span>
          <input value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        {place ? null : (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
          <div className="spool-reason" role="group" aria-label="Kind">
            <span>Kind</span>
            <Chip on={kind === "shelf"} onClick={() => setKind("shelf")}>
              Storage
            </Chip>
            <Chip on={kind === "dryer"} onClick={() => setKind("dryer")}>
              Dryer
            </Chip>
          </div>
        )}
        <div className="spool-form-row">
          {kind === "shelf" && !hasBoxes ? (
            <label>
              <span>Inside</span>
              <select value={parent} onChange={(event) => setParent(event.target.value)}>
                <option value="">Nothing: it stands on its own</option>
                {parents.map((other) => (
                  <option key={other.id} value={other.id}>
                    {other.name}
                  </option>
                ))}
              </select>
            </label>
          ) : null}
          <label>
            <span>Holds</span>
            <input
              inputMode="numeric"
              placeholder="Spools, optional"
              value={capacity}
              onChange={(event) => setCapacity(event.target.value)}
            />
          </label>
        </div>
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
