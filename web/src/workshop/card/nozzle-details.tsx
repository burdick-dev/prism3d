import "./nozzle-details.css";
import type { ReactNode } from "react";
import type { NozzleInfo } from "../data/details";
import { filamentText, nozzleRows, nozzleStatus, nozzleSummary } from "../data/nozzle";
import { HoverDetails } from "./hover-details";

/**
 * A nozzle that shows its details when hovered over, focused, or pressed: a tile in the nozzle
 * rack (Figma frame 20) or a toolhead's temperature tile (frame 21). Each shows one nozzle.
 */
export function NozzleWithDetails({
  title,
  status,
  nozzle,
  className,
  hint,
  onPress,
  children,
}: {
  title: string;
  /** A line under the details, such as why the temperature cannot be set now. */
  hint?: string;
  onPress?: () => void;
  status?: string | undefined;
  nozzle?: NozzleInfo | undefined;
  className: string;
  children: ReactNode;
}) {
  return (
    <HoverDetails
      className={className}
      summary={nozzleSummary(title, status, nozzle)}
      onPress={onPress}
      details={(id) => <NozzleDetails id={id} title={title} status={status} nozzle={nozzle} hint={hint} />}
    >
      {children}
    </HoverDetails>
  );
}

function NozzleDetails({
  id,
  title,
  status,
  nozzle,
  hint,
}: {
  id: string;
  title: string;
  status?: string | undefined;
  nozzle?: NozzleInfo | undefined;
  hint?: string | undefined;
}) {
  const shown = nozzleStatus(status);
  const empty = nozzleRows(nozzle).length === 0 && !filamentText(nozzle);
  return (
    <section
      id={id}
      className="details-panel nozzle-details"
      aria-label={title === "Nozzle" ? "Nozzle" : `Nozzle ${title}`}
    >
      <header className={status === "in_use" ? "in-use" : undefined}>
        <h4>{title}</h4>
        {shown ? <span className="brand">{shown}</span> : null}
      </header>
      <NozzleFacts nozzle={nozzle} />
      {empty ? <p className="empty">The printer does not describe this nozzle.</p> : null}
      {hint ? <p className="empty">{hint}</p> : null}
    </section>
  );
}

/** A nozzle's rows, each left out when not reported. */
function NozzleFacts({ nozzle }: { nozzle?: NozzleInfo | undefined }) {
  const rows = nozzleRows(nozzle);
  const filament = filamentText(nozzle);
  return (
    <dl>
      {rows.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          {label === "Serial" ? (
            <dd className="serial" title={value}>
              {value}
            </dd>
          ) : (
            <dd>{value}</dd>
          )}
        </div>
      ))}
      {filament ? (
        <div>
          <dt>Filament</dt>
          <dd>
            {nozzle?.filament_color ? <i style={{ background: nozzle.filament_color }} aria-hidden="true" /> : null}
            {filament}
            {nozzle?.filament_color && filament !== nozzle.filament_color ? (
              <span className="visually-hidden">, color {nozzle.filament_color}</span>
            ) : null}
          </dd>
        </div>
      ) : null}
    </dl>
  );
}
