import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { grams } from "../data/format";
import { getPlaces, layout, moveSpool, type PlaceCard, type Places, returnSpool } from "../data/places";
import type { Spool } from "../data/spools";
import { type Grid, gridOf, kindParts, spotWords } from "../data/spots";
import { useLoad } from "../data/use-catalog";
import { SpoolDialog } from "./dialog";
import { SpotPicker } from "./spot-picker";

/**
 * Shelves, cabinets and dryers in your order, then printers, each with what it is and how big. The
 * dehumidifier is left out here, as in Figma 237:4004.
 */
function options(places: PlaceCard[]): { place: PlaceCard; detail: string }[] {
  const { storage, printers } = layout(places);
  return [
    ...storage.map((place) => ({ place, detail: kindParts({ ...place, dehumidifier: false }).join(" · ") })),
    ...printers.map((place) => ({ place, detail: place.printer_model ?? "Printer" })),
  ];
}

/** "Bambu Lab PLA Matte · 610 g · not placed · its home is Cube shelf, column 3, row 1". */
function moveDetail(spool: Spool): string {
  const filament = spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : null;
  const home = spool.home && spool.home.path !== spool.place?.path ? `its home is ${spool.home.path}` : null;
  return [filament, grams(spool.remaining_grams), spool.place ? `in ${spool.place.path}` : "not placed", home]
    .filter(Boolean)
    .join(" · ");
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

/** The spot a move to place `id` starts at: where the spool is now, or its home's spot. */
function startingSpot(spool: Spool, id: string | null): { column: number | null; row: number | null } {
  if (id !== null && id === spool.place?.id)
    return { column: spool.place?.column ?? null, row: spool.place?.row ?? null };
  if (id !== null && id === spool.home?.id) return { column: spool.home?.column ?? null, row: spool.home?.row ?? null };
  return { column: null, row: null };
}

/** "Column 3, row 1 is its home.", or "Its home is {path}." when the home has no spot. */
function homeNote(spool: Spool, grid: Grid, placeId: string): string | null {
  const home = spool.home;
  if (!home || home.id !== placeId) return null;
  if (home.row === null) return `Its home is ${home.path}.`;
  return `${spotWords(grid, home.column ?? 1, home.row)} is its home.`;
}

/** The place and spot chosen in Move, starting where the spool is now. */
function useChoice(spool: Spool) {
  const start = spool.place?.id ?? null;
  const [chosen, setChosen] = useState<string | null>(start);
  const [column, setColumn] = useState<number | null>(startingSpot(spool, start).column);
  const [row, setRow] = useState<number | null>(startingSpot(spool, start).row);
  const choose = (id: string | null) => {
    setChosen(id);
    const spot = startingSpot(spool, id);
    setColumn(spot.column);
    setRow(spot.row);
  };
  const unchanged =
    chosen === (spool.place?.id ?? null) &&
    column === (spool.place?.column ?? null) &&
    row === (spool.place?.row ?? null);
  return { chosen, column, row, choose, setColumn, setRow, unchanged };
}

/**
 * Move a spool to another place and a spot in it (Figma 237:4004). Moving it to a shelf or
 * cabinet makes that spot its home; Return to its home puts it back there.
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
  const choice = useChoice(spool);
  // A refusal belongs to the choice it was for; changing the place or spot clears it.
  const chosen = `${choice.chosen}:${choice.column}:${choice.row}`;
  const [failure, setFailure] = useState<{ chosen: string; error: string } | null>(null);
  const error = failure?.chosen === chosen ? failure.error : null;
  const [busy, setBusy] = useState(false);
  const target = value?.places.find((place) => place.id === choice.chosen) ?? null;
  const grid = target ? gridOf(target) : null;
  const finish = (moved: Awaited<ReturnType<typeof returnSpool>>) => {
    setBusy(false);
    if (!moved.ok) return setFailure({ chosen, error: moved.error });
    onMoved(moved.value);
    onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (choice.unchanged) return onClose();
    setBusy(true);
    // A place with one column takes only the row.
    const column = grid && grid.columns > 1 ? (choice.column ?? undefined) : undefined;
    const spot = grid ? { column, row: choice.row ?? undefined } : null;
    finish(await moveSpool(spool.number, choice.chosen, spot));
  };
  const goHome = async () => {
    setBusy(true);
    finish(await returnSpool(spool.number));
  };
  // A move on its way finishes in this dialog, so it cannot close a dialog opened after it.
  const close = () => {
    if (!busy) onClose();
  };
  const radio = (place: PlaceCard | null, detail: string | null) => (
    <label key={place?.id ?? "none"} className="reusable-option">
      <input
        type="radio"
        name="place"
        value={place?.id ?? ""}
        checked={choice.chosen === (place?.id ?? null)}
        onChange={() => choice.choose(place?.id ?? null)}
      />
      <span>
        <strong>{place?.name ?? "Not placed"}</strong>
        {detail ? <small>{detail}</small> : null}
      </span>
    </label>
  );
  const home = spool.home && spool.home.path !== spool.place?.path ? spool.home : null;
  return (
    <SpoolDialog
      title={`Move #${spool.number} ${spool.color?.name ?? "Unknown color"}`}
      detail={moveDetail(spool)}
      className="put-on move-spool"
      onClose={close}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        <fieldset className="reusable-spools">
          <legend className="visually-hidden">Places</legend>
          {value ? options(value.places).map((option) => radio(option.place, option.detail)) : null}
          {radio(null, null)}
        </fieldset>
        {unread ? <Banner>The places could not be read. Reload the page to try again.</Banner> : null}
        {target && grid ? (
          <SpotPicker
            name={target.name}
            grid={grid}
            column={choice.column}
            row={choice.row}
            note={homeNote(spool, grid, target.id)}
            onColumn={choice.setColumn}
            onRow={choice.setRow}
          />
        ) : null}
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          {home ? (
            <button type="button" className="pill secondary move-home" disabled={busy} onClick={goHome}>
              Return to its home
            </button>
          ) : null}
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
