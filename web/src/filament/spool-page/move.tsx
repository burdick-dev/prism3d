import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { getPlaces, layout, moveSpool, type PlaceCard, type Places, returnSpool } from "../data/places";
import type { Spool } from "../data/spools";
import { useLoad } from "../data/use-catalogue";
import { SpoolDialog } from "./dialog";

type Option = { id: string; path: string; detail: string | null };

/** Storage with the boxes inside each, then dryers and printers, as Move lists them. */
function options(places: PlaceCard[]): { label: string; options: Option[] }[] {
  const { storage, printers } = layout(places);
  const option = (place: PlaceCard, path = place.name): Option => ({
    id: place.id,
    path,
    detail: place.capacity === null ? null : `${place.spools.length} of ${place.capacity}`,
  });
  return [
    {
      label: "Storage",
      options: storage
        .filter(({ place }) => place.kind === "shelf")
        .flatMap(({ place, boxes }) => [
          option(place),
          ...boxes.map((box) => option(box, `${place.name} › ${box.name}`)),
        ]),
    },
    {
      label: "Dryers",
      options: storage.filter(({ place }) => place.kind === "dryer").map(({ place }) => option(place)),
    },
    { label: "Printers", options: printers.map((place) => option(place)) },
  ].filter((group) => group.options.length > 0);
}

/**
 * Return and Move for one spool page: while a Return is on its way nothing else moves the spool,
 * and a move that lands clears an earlier Return error.
 */
export function useMoves(number: number, replace: (spool: Spool) => void) {
  const [returning, setReturning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const goHome = async () => {
    setReturning(true);
    const back = await returnSpool(number);
    setReturning(false);
    if (!back.ok) return setError(back.error);
    setError(null);
    replace(back.value);
  };
  const moved = (spool: Spool) => {
    setError(null);
    replace(spool);
  };
  return { returning, error, goHome, moved };
}

/**
 * Move a spool to another place (not drawn in Figma: a list of places like Put on a reusable
 * spool). Moving into storage makes that its home.
 */
export function Move({
  spool,
  onMoved,
  onClose,
}: {
  spool: Spool;
  onMoved: (spool: Spool) => void;
  onClose: () => void;
}) {
  const { value, error: unread } = useLoad<Places>("places for move", getPlaces);
  const [chosen, setChosen] = useState<string | null>(spool.place?.id ?? null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (chosen === (spool.place?.id ?? null)) return onClose();
    setBusy(true);
    const moved = await moveSpool(spool.number, chosen);
    setBusy(false);
    if (!moved.ok) return setError(moved.error);
    onMoved(moved.value);
    onClose();
  };
  // A move on its way finishes in this dialog, so it cannot close a dialog opened after it.
  const close = () => {
    if (!busy) onClose();
  };
  const radio = (option: Option | null) => (
    <label key={option?.id ?? "none"} className="reusable-option">
      <input
        type="radio"
        name="place"
        value={option?.id ?? ""}
        checked={chosen === (option?.id ?? null)}
        onChange={() => setChosen(option?.id ?? null)}
      />
      <span>
        <strong>{option?.path ?? "Not placed"}</strong>
        {option?.detail ? <small>{option.detail}</small> : null}
      </span>
    </label>
  );
  return (
    <SpoolDialog
      title={`Move #${spool.number} ${spool.colour?.name ?? "Unknown colour"}`}
      detail={spool.place ? `Now in ${spool.place.path}.` : "Not placed yet."}
      className="put-on move-spool"
      onClose={close}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        {value
          ? options(value.places).map((group) => (
              <fieldset key={group.label} className="reusable-spools">
                <legend>{group.label}</legend>
                {group.options.map((option) => radio(option))}
              </fieldset>
            ))
          : null}
        <fieldset className="reusable-spools">
          <legend className="visually-hidden">Nowhere</legend>
          {radio(null)}
        </fieldset>
        {unread ? <Banner>The places could not be read. Reload the page to try again.</Banner> : null}
        <p className="spool-note">
          Moving it to storage makes that its home. Moving it to a printer or a dryer keeps the home, so Return puts it
          back.
        </p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" disabled={busy} onClick={close}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? "Moving…" : "Move"}
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}
