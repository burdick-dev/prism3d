import { Banner } from "../../ui";
import type { PlaceCard } from "../data/places";
import { Link } from "../link";
import { placeOptions } from "../spool-page/move";
import { PositionPicker, SpotPicker } from "../spool-page/spot-picker";
import { gridAt, spotReady, type useSpot } from "./spot-choice";

type Choice = ReturnType<typeof useSpot>;

/**
 * The first step of Receive (Figma 729:281): where the spools go. Choosing a place receives
 * nothing; Continue asks to confirm. Only one spool can take an AMS position.
 */
export function ChoosePlace({
  codes,
  places,
  unread,
  choice,
  back,
  onContinue,
}: {
  codes: string[];
  places: PlaceCard[] | null;
  unread: boolean;
  choice: Choice;
  back: string;
  onContinue: () => void;
}) {
  const target = places?.find((place) => place.code === choice.spot.place) ?? null;
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="receive-place">
        <h2 id="receive-place">{`${codes.join(", ")} · Choose a place`}</h2>
        <fieldset className="reusable-spools">
          <legend className="visually-hidden">Places</legend>
          {(places ? placeOptions(places) : []).map(({ place, detail }) => (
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
        {unread ? <Banner>The places could not be read. Reload the page to try again.</Banner> : null}
        {places?.length === 0 ? (
          <p className="invoice-note">
            You have no places yet. <Link href="/filament/places">Add a shelf or cabinet</Link> first.
          </p>
        ) : null}
        <Spots target={target} single={codes.length === 1} choice={choice} />
        <div className="invoice-actions">
          <button
            type="button"
            className="pill primary"
            disabled={!target || !spotReady(target, choice.spot)}
            onClick={onContinue}
          >
            Continue
          </button>
          <Link className="pill secondary" href={back}>
            Cancel
          </Link>
        </div>
      </section>
      <aside className="invoice-card">
        <h2>Still on order</h2>
        <p className="invoice-note">Choosing a place does not receive the spool until you confirm.</p>
      </aside>
    </div>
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
  if (single && target?.kind === "ams" && target.positions) {
    return (
      <PositionPicker
        name={target.name}
        count={target.positions}
        position={choice.spot.position}
        onPosition={choice.setPosition}
      />
    );
  }
  return null;
}
