import type { Ref } from "react";
import { shortDay } from "../data/drying";
import { counted } from "../data/format";
import type { OnePlace } from "../data/places";
import { toPlaceCode } from "./place-code";

/**
 * One place's name, what it holds, and its buttons. A dryer also says when it last dried a spool
 * and can record drying (Figma 213:3590).
 */
export function OnePlaceHeader({
  place,
  spools,
  heading,
  onDry,
}: {
  place: OnePlace["place"];
  spools: number;
  heading: Ref<HTMLHeadingElement>;
  onDry: () => void;
}) {
  const dryer = place.kind === "dryer";
  const summary = [
    ...(dryer ? ["Dryer"] : []),
    counted(spools, "spool", "spools"),
    ...(place.capacity ? [`holds ${place.capacity}`] : []),
    ...(place.last_dried ? [`last dried ${shortDay(place.last_dried)}`] : []),
  ];
  return (
    <header className="filament-header spools-header one-place-header">
      <div>
        <h1 ref={heading} tabIndex={-1}>
          {place.path}
        </h1>
        <p>{summary.join(" · ")}</p>
      </div>
      <div className="places-actions">
        <button type="button" className="pill secondary" onClick={toPlaceCode}>
          Place code
        </button>
        {dryer ? (
          <button type="button" className="pill secondary" onClick={onDry}>
            Record drying
          </button>
        ) : null}
      </div>
    </header>
  );
}
