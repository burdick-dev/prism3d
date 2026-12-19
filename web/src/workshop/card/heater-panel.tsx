import type { AirDuct } from "../data/details";
import type { PrinterError } from "../data/errors";
import { heaterSeries } from "../data/history";
import { chamberRows, nozzleRows, panelReading, panelTitle, type Row } from "../data/panel-text";
import { heaterChoices, offOnly } from "../data/presets";
import { bambuControls, type Printer } from "../data/printers";
import type { Reading } from "../data/readings";
import { notices, type Outcome } from "../data/requests";
import { AirDuctToggle } from "./air-duct-toggle";
import { MonitoringDetail } from "./control-access";
import { PanelHistory, PanelMore } from "./history";
import { Panel, PanelValue } from "./panel";
import { PlaceMessage } from "./place-message";
import { SetTarget } from "./set-target";

export type HeaterActions = {
  onSetTemperature?: (heater: string, target: number) => Promise<Outcome>;
  onSetAirDuct?: (mode: number) => Promise<Outcome>;
  onEdit?: () => void;
};

/**
 * A temperature tile's panel (Figma, Temperature panel and History): the reading and its target,
 * its graph, then folded under it the heater's details, the chamber's air duct, and Set
 * temperature when Prism3D can set this heater. While the
 * printer prints, Set temperature says it waits for idle. A message about the heater shows under
 * the reading, and while it is raised Set temperature offers Off alone.
 */
export function HeaterPanel({
  printer,
  reading,
  message = null,
  idle,
  actions,
  onClose,
}: {
  printer: Printer;
  reading: Reading;
  message?: PrinterError | null;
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
          {message ? <PlaceMessage error={message} /> : null}
          <PanelHistory printerId={printer.id} series={heaterSeries(reading)} name={seriesName} unit="°" />
          {bambuControls(printer) === "monitoring_only" ? (
            <MonitoringDetail
              detail="Temperature can’t be set from Prism3D while this printer is monitoring only."
              onEdit={actions.onEdit}
            />
          ) : null}
          <HeaterMore
            printer={printer}
            reading={reading}
            heated={heated}
            chamber={chamber}
            idle={idle}
            blocked={idle ? undefined : notices.idleOnly}
            faulted={!!message}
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
  blocked,
  faulted,
  actions,
  onDone,
}: {
  printer: Printer;
  reading: Reading;
  heated: boolean;
  chamber: boolean;
  idle: boolean;
  /** Why Set temperature is not offered now, if it isn't. */
  blocked?: string;
  /** Whether the printer reports a fault on this heater, so only Off is offered. */
  faulted: boolean;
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
      {duct ? <AirDuctToggle duct={duct} idle={idle} onSet={onSetAirDuct} /> : null}
      {setTemperature && heater ? (
        <SetTarget
          name="Set temperature"
          unit="°"
          reading={reading.value}
          choices={setChoices(printer, heater, reading.target, faulted)}
          blocked={blocked}
          folded
          onSet={(target) => setTemperature(heater, target)}
          onDone={onDone}
        />
      ) : null}
    </PanelMore>
  );
}

/** The setter's choices: Off alone while the printer reports a fault on the heater. */
function setChoices(printer: Printer, heater: string, target: number | null | undefined, faulted: boolean) {
  const choices = heaterChoices(printer, heater, target);
  return faulted ? offOnly(choices, notices.heaterFault) : choices;
}

/** The chamber's air duct, when the printer has one and Prism3D can switch it. */
function chamberDuct(printer: Printer, chamber: boolean, actions: HeaterActions) {
  const onSetAirDuct = chamber ? actions.onSetAirDuct : undefined;
  const show = chamber && (onSetAirDuct || bambuControls(printer) === "monitoring_only");
  const duct: AirDuct | null = (show && printer.details?.air_duct) || null;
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
