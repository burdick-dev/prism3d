import "./power-readings.css";
import type { PrinterPowerReading } from "../data/use-power-readings";

function plugText(state: string) {
  if (state === "on") return "On";
  if (state === "off") return "Off";
  return state === "unavailable" ? "Unavailable" : state;
}

/** The live meter and plug are independent of what the printer itself reports. */
export function CardPowerReadings({ reading }: { reading?: PrinterPowerReading }) {
  const { power, plug_state: plug } = reading ?? {};
  if (!power && !plug) return null;

  return (
    <section aria-label="Power readings">
      <dl className="power-readings">
        {power ? (
          <>
            <dt>Power now</dt>
            <dd>
              {power.state === "unavailable" ? "Unavailable" : [power.state, power.unit].filter(Boolean).join(" ")}
            </dd>
          </>
        ) : null}
        {plug ? (
          <>
            <dt>Plug</dt>
            <dd>{plugText(plug.state)}</dd>
          </>
        ) : null}
      </dl>
    </section>
  );
}
