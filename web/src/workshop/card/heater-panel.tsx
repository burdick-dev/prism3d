import type { ReactElement } from "react";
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
  onSetTemperature?: ((heater: string, target: number) => Promise<Outcome>) | undefined;
  onSetAirDuct?: ((mode: number) => Promise<Outcome>) | undefined;
  onEdit?: (() => void) | undefined;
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
  savedTarget,
  message = null,
  idle,
  actions,
  onClose,
}: {
  printer: Printer;
  reading: Reading;
  savedTarget?: number | undefined;
  message?: PrinterError | null;
  idle: boolean;
  actions: HeaterActions;
  onClose: () => void;
}) {
  const heater = settableHeater(printer, reading.heater);
  const heated = Boolean(heater);
  const series = seriesName(reading);
  const monitoring = bambuControls(printer) === "monitoring_only";
  const setters = monitoring ? {} : actions;
  const rows = heaterRows(printer, reading, series, heated);
  const duct = chamberDuct(printer, series, monitoring, setters.onSetAirDuct);
  return (
    <Panel title={panelTitle(reading.label)} badge={activeBadge(reading)} onClose={onClose}>
      {(close) => (
        <>
          <PanelValue
            value={reading.value}
            unit="°"
            reading={panelReading({ ...reading, target: reading.target ?? savedTarget }, heated)}
          />
          {savedTarget != null && <p className="job-detail">Target from Prusa Connect</p>}
          {message ? <PlaceMessage error={message} /> : null}
          <PanelHistory printerId={printer.id} series={heaterSeries(reading)} name={series} unit="°" />
          {monitoring ? (
            <MonitoringDetail
              detail="Temperature can’t be set from Prism3D while this printer is monitoring only."
              onEdit={actions.onEdit}
            />
          ) : null}
          <HeaterMore
            details={heaterDetails(rows, duct, idle, setters.onSetAirDuct)}
            setter={temperatureSetter({
              printer,
              reading,
              heater,
              idle,
              faulted: Boolean(message),
              onSet: setters.onSetTemperature,
              onDone: close,
            })}
          />
        </>
      )}
    </Panel>
  );
}

function seriesName({ heater, label }: Reading) {
  if (heater === "chamber" || label === "Chamber") return "Chamber";
  return heater === "bed" ? "Bed" : "Nozzle";
}

function activeBadge({ several, active, activeKnown }: Reading) {
  return several && active && activeKnown !== false ? "Active" : undefined;
}

/** Hardware support, independent of whether the person can send a command. */
function settableHeater(printer: Printer, heater: Reading["heater"]) {
  if (heater && printer.settable?.includes(heater)) return heater;
  return undefined;
}

/** Keep the existing disclosure only when it has details or a temperature setter. */
function HeaterMore({ details, setter }: { details: ReactElement | null; setter: ReactElement | null }) {
  if (!details && !setter) return null;
  return (
    <PanelMore title={setter ? "Details and Set temperature" : "Details"}>
      {details}
      {setter}
    </PanelMore>
  );
}

function heaterDetails(
  rows: Row[],
  duct: AirDuct | null | undefined,
  idle: boolean,
  onSetAirDuct: HeaterActions["onSetAirDuct"],
) {
  if (rows.length === 0 && !duct) return null;
  return (
    <>
      <PanelRows rows={rows} />
      {duct ? <AirDuctToggle duct={duct} idle={idle} onSet={onSetAirDuct} /> : null}
    </>
  );
}

function heaterRows(printer: Printer, reading: Reading, series: ReturnType<typeof seriesName>, heated: boolean) {
  if (series === "Chamber") return chamberRows(printer, heated);
  return nozzleRows(printer, reading.heater ?? reading.label, reading.nozzle);
}

/** A duct belongs to the chamber. Monitoring keeps its reported mode visible without a setter. */
function chamberDuct(
  printer: Printer,
  series: ReturnType<typeof seriesName>,
  monitoring: boolean,
  onSet: HeaterActions["onSetAirDuct"],
) {
  if (series === "Chamber" && (monitoring || onSet)) return printer.details?.air_duct;
  return undefined;
}

function temperatureSetter({
  printer,
  reading,
  heater,
  idle,
  faulted,
  onSet,
  onDone,
}: {
  printer: Printer;
  reading: Reading;
  heater: string | undefined;
  idle: boolean;
  faulted: boolean;
  onSet: HeaterActions["onSetTemperature"];
  onDone: () => void;
}) {
  if (!heater || !onSet) return null;
  return (
    <SetTarget
      name="Set temperature"
      unit="°"
      reading={reading.value}
      choices={setChoices(printer, heater, reading.target, faulted)}
      blocked={idle ? undefined : notices.idleOnly}
      folded
      onSet={(target) => onSet(heater, target)}
      onDone={onDone}
    />
  );
}

/** The setter's choices: Off alone while the printer reports a fault on the heater. */
function setChoices(printer: Printer, heater: string, target: number | null | undefined, faulted: boolean) {
  const choices = heaterChoices(printer, heater, target);
  return faulted ? offOnly(choices, notices.heaterFault) : choices;
}

/** A panel's details, a row each: the name on the left, the value and its second line on the right. */
export function PanelRows({ rows }: { rows: Row[] }) {
  if (rows.length === 0) return null;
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
