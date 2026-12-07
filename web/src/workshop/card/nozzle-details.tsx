import "./nozzle-details.css";
import type { ReactNode } from "react";
import type { NozzleInfo } from "../data/details";
import { nozzleRows, nozzleStatus, nozzleSummary } from "../data/nozzle";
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
  status?: string;
  nozzle?: NozzleInfo;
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
  status?: string;
  nozzle?: NozzleInfo;
  hint?: string;
}) {
  const shown = nozzleStatus(status);
  const rows = nozzleRows(nozzle);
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
      <dl>
        {rows.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
        {nozzle?.filament ? (
          <div>
            <dt>Filament</dt>
            <dd>
              {nozzle.filament_color ? <i style={{ background: nozzle.filament_color }} aria-hidden="true" /> : null}
              {nozzle.filament}
            </dd>
          </div>
        ) : null}
      </dl>
      {rows.length === 0 && !nozzle?.filament ? (
        <p className="empty">The printer does not describe this nozzle.</p>
      ) : null}
      {hint ? <p className="empty">{hint}</p> : null}
    </section>
  );
}
