import type { AirDuct } from "../data/details";
import { chamberRows, nozzleRows, panelReading, panelTitle, type Row } from "../data/panel-text";
import { heaterChoices } from "../data/presets";
import type { Printer, Reading } from "../data/printers";
import { notices, type Outcome } from "../data/requests";
import { AirDuctToggle } from "./air-duct-toggle";
import { Panel, PanelValue } from "./panel";
import { SetTarget } from "./set-target";

export type HeaterActions = {
  onSetTemperature?: (heater: string, target: number) => Promise<Outcome>;
  onSetAirDuct?: (mode: number) => Promise<Outcome>;
};

/**
 * A temperature tile's panel (Figma, Temperature panel): the reading and its target, the heater's
 * details, the chamber's air duct, and Set temperature when Prism3D can set this heater. While the
 * printer prints, Set temperature says it waits for idle.
 */
export function HeaterPanel({
  printer,
  reading,
  idle,
  actions,
  onClose,
}: {
  printer: Printer;
  reading: Reading;
  idle: boolean;
  actions: HeaterActions;
  onClose: () => void;
}) {
  const heater = reading.heater;
  const heated = !!heater && (printer.settable ?? []).includes(heater);
  const settable = heated && !!actions.onSetTemperature;
  const chamber = heater === "chamber" || reading.label === "Chamber";
  const rows = chamber
    ? chamberRows(printer, heated)
    : nozzleRows(printer, reading.heater ?? reading.label, reading.nozzle);
  const duct: AirDuct | null | undefined = chamber && actions.onSetAirDuct ? printer.details?.air_duct : null;
  const badge = reading.several && reading.active && reading.activeKnown !== false ? "Active" : undefined;
  return (
    <Panel title={panelTitle(reading.label)} badge={badge} onClose={onClose}>
      {(close) => (
        <>
          <PanelValue value={reading.value} unit="°" reading={panelReading(reading, heated)} />
          {rows.length > 0 ? <PanelRows rows={rows} /> : null}
          {duct && actions.onSetAirDuct ? <AirDuctToggle duct={duct} idle={idle} onSet={actions.onSetAirDuct} /> : null}
          {settable && heater && actions.onSetTemperature ? (
            <SetTarget
              name="Set temperature"
              unit="°"
              reading={reading.value}
              choices={heaterChoices(printer, heater, reading.target)}
              blocked={idle ? undefined : notices.idleOnly}
              onSet={(target) =>
                (actions.onSetTemperature as NonNullable<HeaterActions["onSetTemperature"]>)(heater, target)
              }
              onDone={close}
            />
          ) : null}
        </>
      )}
    </Panel>
  );
}

/** A panel's details, a row each: the name on the left, the value and its second line on the right. */
export function PanelRows({ rows }: { rows: Row[] }) {
  return (
    <dl className="panel-rows">
      {rows.map((row) => (
        <div key={row.name}>
          <dt>{row.name}</dt>
          <dd>
            <span>
              {row.color ? <i style={{ background: row.color }} aria-hidden="true" /> : null}
              {row.value}
            </span>
            {row.detail ? <small>{row.detail}</small> : null}
          </dd>
        </div>
      ))}
    </dl>
  );
}
