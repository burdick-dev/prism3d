import "./detail.css";
import { type Details, nozzleSize } from "../data/details";
import { NozzleWithDetails } from "./nozzle-details";
import { CardSection } from "./section";

/** One tile per nozzle with its size and the colour it holds. A single nozzle shows nothing. */
export function CardNozzles({ details }: { details: Details }) {
  if (details.nozzles.length < 2) return null;
  return (
    <CardSection title="Toolheads">
      <ul className="nozzles">
        {details.nozzles.map((nozzle) => (
          <li key={nozzle.label} aria-current={nozzle.active || undefined}>
            <NozzleWithDetails
              title={rackTitle(nozzle.label)}
              status={nozzle.status}
              nozzle={nozzle.info}
              className={nozzle.active ? "nozzle active" : "nozzle"}
            >
              <span>{nozzle.label}</span>
              <strong>
                {nozzleSize(nozzle.diameter)}
                <span className="visually-hidden"> mm nozzle</span>
              </strong>
              <i
                className={nozzle.color ? undefined : "unloaded"}
                style={nozzle.color ? { background: nozzle.color } : undefined}
                aria-hidden="true"
              />
            </NozzleWithDetails>
          </li>
        ))}
      </ul>
    </CardSection>
  );
}

/** "Toolhead 1" for a rack position, "Left" for a hotend. */
function rackTitle(label: string) {
  return /^\d+$/.test(label) ? `Toolhead ${label}` : label;
}

export function CardFans({ details }: { details: Details }) {
  if (details.fans.length === 0) return null;
  return (
    <CardSection title="Fans">
      <div className="temps fans">
        {details.fans.map((fan) => (
          <p key={fan.label}>
            <span>{fan.label}</span>
            <strong>{Math.round(fan.percent)}%</strong>
          </p>
        ))}
      </div>
    </CardSection>
  );
}
