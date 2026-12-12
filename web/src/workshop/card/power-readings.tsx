import "./power-readings.css";
import { useState } from "react";
import { Banner } from "../../ui";
import type { Printer } from "../data/printers";
import type { PrinterPowerReading } from "../data/use-power-readings";
import { PlugControl } from "./plug-control";

function plugText(state: string) {
  if (state === "on") return "On";
  if (state === "off") return "Off";
  return state === "unavailable" ? "Unavailable" : state;
}

/** The live meter and plug are independent of what the printer itself reports. */
export function CardPowerReadings({
  printer,
  reading,
  refresh,
}: {
  printer: Printer;
  reading?: PrinterPowerReading;
  refresh?: () => void;
}) {
  const [notice, setNotice] = useState<string | null>(null);
  const { power, plug_state: plug } = reading ?? {};
  if (!power && !plug) return null;

  return (
    <section className="power-footer" aria-label="Power readings">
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
      {notice ? <Banner>{notice}</Banner> : null}
      {refresh && reading?.revision && (plug?.state === "on" || plug?.state === "off") ? (
        <PlugControl
          key={`${reading.revision}:${plug.state}`}
          printer={printer}
          revision={reading.revision}
          state={plug.state}
          refresh={refresh}
          onNotice={setNotice}
        />
      ) : null}
    </section>
  );
}
