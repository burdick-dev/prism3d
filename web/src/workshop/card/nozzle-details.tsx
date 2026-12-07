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
  children,
}: {
  title: string;
  status?: string;
  nozzle?: NozzleInfo;
  className: string;
  children: ReactNode;
}) {
  return (
    <HoverDetails
      className={className}
      summary={nozzleSummary(title, status, nozzle)}
      details={(id) => <NozzleDetails id={id} title={title} status={status} nozzle={nozzle} />}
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
}: {
  id: string;
  title: string;
  status?: string;
  nozzle?: NozzleInfo;
}) {
  const shown = nozzleStatus(status);
  const rows = nozzleRows(nozzle);
  const filament = filamentText(nozzle);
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
                <span className="visually-hidden">, colour {nozzle.filament_color}</span>
              ) : null}
            </dd>
          </div>
        ) : null}
      </dl>
      {rows.length === 0 && !filament ? <p className="empty">The printer does not describe this nozzle.</p> : null}
    </section>
  );
}
