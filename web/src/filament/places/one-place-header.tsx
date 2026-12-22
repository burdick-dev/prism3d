import type { Ref } from "react";
import { useAccess } from "../../access";
import { shortDay } from "../data/drying";
import { counted } from "../data/format";
import type { Climate } from "../data/place-climate";
import type { OnePlace } from "../data/places";
import { kindParts } from "../data/spots";
import { ManageDryer } from "../drying/manage-dryer";
import { StockChange } from "../frame";
import { PlaceClimate } from "./climate";
import { toPlaceCode } from "./place-code";

/**
 * One place's name, what kind it is and how big, what it holds, and its buttons. A dryer also says when it last dried a spool
 * and can record drying (Figma 213:3590). An AMS is only renamed, and an external holder is named
 * after its printer, so it has no Edit.
 */
export function OnePlaceHeader({
  place,
  spools,
  climate,
  heading,
  onEdit,
  onDry,
}: {
  place: OnePlace["place"];
  spools: number;
  climate?: Climate | undefined;
  heading: Ref<HTMLHeadingElement>;
  onEdit: () => void;
  onDry: () => void;
}) {
  const dryer = place.kind === "dryer";
  const admin = useAccess().role === "admin";
  const summary = [
    ...kindParts(place),
    counted(spools, "spool", "spools"),
    ...(place.last_dried ? [`last dried ${shortDay(place.last_dried)}`] : []),
  ];
  return (
    <header className="filament-header spools-header one-place-header">
      <div>
        <h1 ref={heading} tabIndex={-1}>
          {place.path}
        </h1>
        <p>{summary.join(" · ")}</p>
        <PlaceClimate climate={climate} />
      </div>
      <div className="places-actions">
        <button type="button" className="pill secondary" onClick={toPlaceCode}>
          Place code
        </button>
        <StockChange>
          {place.kind === "external" ? null : (
            <button type="button" className="pill secondary" onClick={onEdit}>
              {place.kind === "ams" ? "Rename" : "Edit"}
            </button>
          )}
          {dryer && admin ? (
            <ManageDryer name={place.name} code={place.code} onDry={onDry} />
          ) : dryer ? (
            <button type="button" className="pill secondary" onClick={onDry}>
              Record drying
            </button>
          ) : null}
        </StockChange>
      </div>
    </header>
  );
}
