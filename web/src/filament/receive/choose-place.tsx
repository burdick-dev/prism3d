import type { ReactNode } from "react";
import { Banner } from "../../ui";
import type { PlaceCard } from "../data/places";
import { Link } from "../link";
import { placeOptions } from "../spool-page/move";
import { PositionPicker, SpotPicker } from "../spool-page/spot-picker";
import { gridAt, spotReady, type useSpot } from "./spot-choice";

type Choice = ReturnType<typeof useSpot>;

type Props = {
  title: string;
  /** One spool, which alone can take an AMS position. */
  single: boolean;
  places: PlaceCard[] | null;
  unread: boolean;
  choice: Choice;
  back: string;
  onContinue: () => void;
  /** What choosing the place does, beside it. */
  aside: ReactNode;
};

/**
 * Where the spools go, for Receive (Figma 729:281) and an invoice's spools that arrived (729:252).
 * Choosing a place stores nothing; Continue goes on to confirm.
 */
export function ChoosePlace({ title, single, places, unread, choice, back, onContinue, aside }: Props) {
  const target = places?.find((place) => place.code === choice.spot.place) ?? null;
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="choose-place">
        <h2 id="choose-place">{title}</h2>
        <PlaceRadios places={roomFor(places ?? [], single)} choice={choice} />
        <PlacesProblem places={places} unread={unread} />
        <Spots target={target} single={single} choice={choice} />
        <div className="invoice-actions">
          <button type="button" className="pill primary" disabled={!ready(target, choice)} onClick={onContinue}>
            Continue
          </button>
          <Link className="pill secondary" href={back}>
            Cancel
          </Link>
        </div>
      </section>
      {aside}
    </div>
  );
}

/** Whether Continue can go on: a place, with a whole spot when it has spots. */
const ready = (target: PlaceCard | null, choice: Choice) => target !== null && spotReady(target, choice.spot);

/** The places that take the spools: an external holder takes one. */
const roomFor = (places: PlaceCard[], single: boolean) =>
  single ? places : places.filter((place) => place.kind !== "external");

/** Your places, each with what it is, to choose one. */
function PlaceRadios({ places, choice }: { places: PlaceCard[]; choice: Choice }) {
  return (
    <fieldset className="reusable-spools">
      <legend className="visually-hidden">Places</legend>
      {placeOptions(places).map(({ place, detail }) => (
        <label key={place.code} className="reusable-option">
          <input
            type="radio"
            name="place"
            value={place.code}
            checked={choice.spot.place === place.code}
            onChange={() => choice.choose(place.code)}
          />
          <span>
            <strong>{place.name}</strong>
            {detail ? <small>{detail}</small> : null}
          </span>
        </label>
      ))}
    </fieldset>
  );
}

/** Places that could not be read, or none yet. */
function PlacesProblem({ places, unread }: { places: PlaceCard[] | null; unread: boolean }) {
  if (unread) return <Banner>The places could not be read. Reload the page to try again.</Banner>;
  if (places?.length !== 0) return null;
  return (
    <p className="invoice-note">
      You have no places yet. <Link href="/filament/places">Add a shelf or cabinet</Link> first.
    </p>
  );
}

/** The spot in a shelf or cabinet, or the position in an AMS for a single spool. */
function Spots({ target, single, choice }: { target: PlaceCard | null; single: boolean; choice: Choice }) {
  const grid = gridAt(target);
  if (target && grid) {
    return (
      <SpotPicker
        name={target.name}
        grid={grid}
        column={choice.spot.column}
        row={choice.spot.row}
        note={null}
        onColumn={choice.setColumn}
        onRow={choice.setRow}
      />
    );
  }
  return single ? <Position target={target} choice={choice} /> : null;
}

/** The position in an AMS, which only one spool can take. */
function Position({ target, choice }: { target: PlaceCard | null; choice: Choice }) {
  if (target?.kind !== "ams" || !target.positions) return null;
  return (
    <PositionPicker
      name={target.name}
      count={target.positions}
      position={choice.spot.position}
      onPosition={choice.setPosition}
    />
  );
}
