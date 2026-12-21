import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { grams } from "../data/format";
import { getPlaces, moveSpool, type PlaceCard, type Places, returnSpool, type SpotChoice } from "../data/places";
import { layout, moveDetail as printerDetail } from "../data/printer-places";
import { keys, useRead } from "../data/query";
import { nameOf } from "../data/spool-names";
import { HOLDING, type Spool } from "../data/spools";
import { type Grid, gridOf, kindParts } from "../data/spots";
import { SpoolDialog } from "./dialog";
import { homeNote, useChoice } from "./move-choice";
import { PositionPicker, SpotPicker } from "./spot-picker";

/**
 * Shelves, cabinets and dryers in your order, then each printer's AMS units and external holders,
 * then AMS units no printer reports now; each with what it is and how big. The dehumidifier is left
 * out here, as in Figma 237:4004.
 */
function placeOptions(places: PlaceCard[]) {
  const { storage, printers, detached } = layout(places);
  const printed = [
    ...printers.flatMap((group) => [...group.units, ...group.holders]),
    ...detached.filter((place) => place.kind === "ams"),
  ];
  return [
    ...storage.map((place) => ({ place, detail: kindParts({ ...place, dehumidifier: false }).join(" · ") })),
    ...printed.map((place) => ({ place, detail: printerDetail(place) })),
    { place: null, detail: null },
  ];
}

type Choices = { places: PlaceCard[]; chosen: string | null; choose: (code: string | null) => void };

/** Move, Receive and arrived invoices all offer Holding, even before a physical place exists. */
export function PlaceRadios({ places, chosen, choose }: Choices) {
  return (
    <fieldset className="reusable-spools">
      <legend className="visually-hidden">Places</legend>
      {placeOptions(places).map(({ place, detail }) => (
        <label key={place?.code ?? "none"} className="reusable-option">
          <input
            type="radio"
            name="place"
            value={place?.code ?? ""}
            checked={chosen === (place?.code ?? null)}
            onChange={() => choose(place?.code ?? null)}
          />
          <span>
            <strong>{place?.name ?? HOLDING}</strong>
            {detail ? <small>{detail}</small> : null}
          </span>
        </label>
      ))}
    </fieldset>
  );
}

/** What a move sends for the chosen spot: a row and column, unless the place has one; or an AMS position. */
function spotOf(target: PlaceCard | null, grid: Grid | null, choice: ReturnType<typeof useChoice>): SpotChoice | null {
  if (target?.kind === "ams") return choice.position === null ? null : { position: choice.position };
  if (!grid) return null;
  const column = grid.columns > 1 ? (choice.column ?? undefined) : undefined;
  return { column, row: choice.row ?? undefined };
}

/** "Bambu Lab PLA Matte · 610 g · in Holding · its home is Cube shelf, column 3, row 1". */
function moveDetail(spool: Spool): string {
  const filament = spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : null;
  const home = spool.home && spool.home.path !== spool.place?.path ? `its home is ${spool.home.path}` : null;
  return [filament, grams(spool.remaining_grams), `in ${spool.place?.path ?? HOLDING}`, home]
    .filter(Boolean)
    .join(" · ");
}

/**
 * Return and Move for one spool page: while a Return is on its way nothing else moves the spool,
 * and a move that lands clears an earlier Return error.
 */
export function useMoves(code: string, replace: (spool: Spool) => void) {
  const [returning, setReturning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const goHome = async () => {
    setReturning(true);
    const back = await returnSpool(code);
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
 * Move a spool to another place and a spot in it, or a position in an AMS (Figma 237:4004). Moving
 * it to a shelf or cabinet makes that spot its home; Return to its home puts it back there.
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
  const { value, error: unread } = useRead<Places>(keys.places, getPlaces);
  const choice = useChoice(spool);
  // A refusal belongs to the choice it was for; changing the place or spot clears it.
  const chosen = `${choice.chosen}:${choice.column}:${choice.row}:${choice.position}`;
  const [failure, setFailure] = useState<{ chosen: string; error: string } | null>(null);
  const error = failure?.chosen === chosen ? failure.error : null;
  const [busy, setBusy] = useState(false);
  const target = value?.places.find((place) => place.code === choice.chosen) ?? null;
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
    finish(await moveSpool(spool.code, choice.chosen, spotOf(target, grid, choice)));
  };
  const goHome = async () => {
    setBusy(true);
    finish(await returnSpool(spool.code));
  };
  // A move on its way finishes in this dialog, so it cannot close a dialog opened after it.
  const close = () => {
    if (!busy) onClose();
  };
  const home = spool.home && spool.home.path !== spool.place?.path ? spool.home : null;
  return (
    <SpoolDialog
      title={`Move spool ${nameOf(spool)}`}
      detail={moveDetail(spool)}
      className="put-on move-spool"
      onClose={close}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        <PlaceRadios places={value?.places ?? []} chosen={choice.chosen} choose={choice.choose} />
        {unread ? <Banner>The places could not be read. Reload the page to try again.</Banner> : null}
        {target && grid ? (
          <SpotPicker
            name={target.name}
            grid={grid}
            column={choice.column}
            row={choice.row}
            note={homeNote(spool, grid, target.code)}
            onColumn={choice.setColumn}
            onRow={choice.setRow}
          />
        ) : null}
        {target?.kind === "ams" && target.positions ? (
          <PositionPicker
            name={target.name}
            count={target.positions}
            position={choice.position}
            onPosition={choice.setPosition}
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
