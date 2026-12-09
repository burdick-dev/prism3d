import type { AirDuct } from "../data/details";
import { heaterSeries } from "../data/history";
import { chamberRows, nozzleRows, panelReading, panelTitle, type Row } from "../data/panel-text";
import { heaterChoices } from "../data/presets";
import type { Printer, Reading } from "../data/printers";
import { notices, type Outcome } from "../data/requests";
import { AirDuctToggle } from "./air-duct-toggle";
import { PanelHistory, PanelMore } from "./history";
import { Panel, PanelValue } from "./panel";
import { SetTarget } from "./set-target";

export type HeaterActions = {
  onSetTemperature?: (heater: string, target: number) => Promise<Outcome>;
  onSetAirDuct?: (mode: number) => Promise<Outcome>;
};

/**
 * A temperature tile's panel (Figma, Temperature panel and History): the reading and its target,
 * its graph, then folded under it the heater's details, the chamber's air duct, and Set
 * temperature when Prism3D can set this heater. While the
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
  const chamber = heater === "chamber" || reading.label === "Chamber";
  const seriesName = chamber ? "Chamber" : heater === "bed" ? "Bed" : "Nozzle";
  const badge = reading.several && reading.active && reading.activeKnown !== false ? "Active" : undefined;
  return (
    <Panel title={panelTitle(reading.label)} badge={badge} onClose={onClose}>
      {(close) => (
        <>
          <PanelValue value={reading.value} unit="°" reading={panelReading(reading, heated)} />
          <PanelHistory printerId={printer.id} series={heaterSeries(reading)} name={seriesName} unit="°" />
          <HeaterMore
            printer={printer}
            reading={reading}
            heated={heated}
            chamber={chamber}
            idle={idle}
            actions={actions}
            onDone={close}
          />
        </>
      )}
    </Panel>
  );
}

/** Folded under the graph: the heater's details, the chamber's air duct, and Set temperature. */
function HeaterMore({
  printer,
  reading,
  heated,
  chamber,
  idle,
  actions,
  onDone,
}: {
  printer: Printer;
  reading: Reading;
  heated: boolean;
  chamber: boolean;
  idle: boolean;
  actions: HeaterActions;
  onDone: () => void;
}) {
  const heater = reading.heater;
  const setTemperature = heated && heater ? actions.onSetTemperature : undefined;
  const rows = chamber
    ? chamberRows(printer, heated)
    : nozzleRows(printer, reading.heater ?? reading.label, reading.nozzle);
  const { duct, onSetAirDuct } = chamberDuct(printer, chamber, actions);
  if (rows.length === 0 && !duct && !setTemperature) return null;
  return (
    <PanelMore title={setTemperature ? "Details and Set temperature" : "Details"}>
      {rows.length > 0 ? <PanelRows rows={rows} /> : null}
      {duct && onSetAirDuct ? <AirDuctToggle duct={duct} idle={idle} onSet={onSetAirDuct} /> : null}
      {setTemperature && heater ? (
        <SetTarget
          name="Set temperature"
          unit="°"
          reading={reading.value}
          choices={heaterChoices(printer, heater, reading.target)}
          blocked={idle ? undefined : notices.idleOnly}
          folded
          onSet={(target) => setTemperature(heater, target)}
          onDone={onDone}
        />
      ) : null}
    </PanelMore>
  );
}

/** The chamber's air duct, when the printer has one and Prism3D can switch it. */
function chamberDuct(printer: Printer, chamber: boolean, actions: HeaterActions) {
  const onSetAirDuct = chamber ? actions.onSetAirDuct : undefined;
  const duct: AirDuct | null = (onSetAirDuct && printer.details?.air_duct) || null;
  return { duct, onSetAirDuct };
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
